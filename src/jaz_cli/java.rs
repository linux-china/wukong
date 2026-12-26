//! Find the `java` executable and identify the JDK behind it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variables that inject options into every JVM.
const JAVA_OPTION_VARIABLES: [&str; 3] = ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"];

#[derive(Debug, Clone, PartialEq)]
pub struct JdkInfo {
    /// Feature version: 8, 11, 17, 21, 25...
    pub major: u32,
    pub vendor: String,
    /// `false` for other VMs, such as OpenJ9, which don't know HotSpot's GC flags
    pub hotspot: bool,
}

impl JdkInfo {
    /// JDKs certified by Azure jaz: Eclipse Temurin 8, Microsoft Build of OpenJDK 11, 17, 21, 25.
    pub fn is_certified(&self) -> bool {
        self.hotspot
            && match self.major {
                8 => self.vendor.contains("Temurin") || self.vendor.contains("Adoptium"),
                11 | 17 | 21 | 25 => self.vendor.contains("Microsoft"),
                _ => false,
            }
    }
}

/// `$JAVA_HOME/bin/java` if it exists, otherwise `java` from `PATH`.
pub fn find_java(java_home: Option<OsString>) -> Option<PathBuf> {
    java_home
        .filter(|home| !home.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join("bin")
                .join(format!("java{}", std::env::consts::EXE_SUFFIX))
        })
        .filter(|java| java.is_file())
        .or_else(|| which::which("java").ok())
}

/// Identify the JDK from its `release` file, and only start a JVM when there is none, such as
/// for a `java` shim script.
pub fn detect_jdk(java: &Path) -> Option<JdkInfo> {
    read_release_file(java)
        .and_then(|content| parse_release(&content))
        .or_else(|| probe_java(java))
}

fn read_release_file(java: &Path) -> Option<String> {
    let java = java.canonicalize().ok()?;
    let home = java.parent()?.parent()?;
    std::fs::read_to_string(home.join("release"))
        .or_else(|err| match home.parent() {
            // JDK 8: $JAVA_HOME/jre/bin/java
            Some(parent) if home.ends_with("jre") => {
                std::fs::read_to_string(parent.join("release"))
            }
            _ => Err(err),
        })
        .ok()
}

fn parse_release(content: &str) -> Option<JdkInfo> {
    let get = |name: &str| find_property(content, name).unwrap_or_default();
    Some(JdkInfo {
        major: parse_major_version(&get("JAVA_VERSION"))?,
        vendor: get("IMPLEMENTOR"),
        hotspot: !get("JVM_VARIANT").eq_ignore_ascii_case("openj9"),
    })
}

fn probe_java(java: &Path) -> Option<JdkInfo> {
    let mut command = Command::new(java);
    command.args(["-XshowSettings:properties", "-version"]);
    // user options may start agents or change the output
    for name in JAVA_OPTION_VARIABLES {
        command.env_remove(name);
    }
    let output = command.output().ok()?;
    parse_settings(&String::from_utf8_lossy(&output.stderr))
}

fn parse_settings(content: &str) -> Option<JdkInfo> {
    let get = |name: &str| find_property(content, name).unwrap_or_default();
    Some(JdkInfo {
        major: parse_major_version(&get("java.version"))?,
        vendor: get("java.vendor"),
        hotspot: !get("java.vm.name").contains("OpenJ9"),
    })
}

/// Value of a `name="value"` or `name = value` line.
fn find_property(content: &str, name: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then(|| value.trim().trim_matches('"').to_string())
    })
}

/// `1.8.0_392` -> 8, `17.0.9` -> 17, `25-ea` -> 25
fn parse_major_version(version: &str) -> Option<u32> {
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .map(|part| part.parse::<u32>().ok());
    match parts.next()?? {
        1 => parts.next()?,
        major => Some(major),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("1.8.0_392", Some(8))]
    #[case("11.0.21", Some(11))]
    #[case("25.0.5.1", Some(25))]
    #[case("26-ea", Some(26))]
    #[case("21", Some(21))]
    #[case("", None)]
    #[case("unknown", None)]
    fn test_parse_major_version(#[case] version: &str, #[case] expected: Option<u32>) {
        assert_eq!(parse_major_version(version), expected);
    }

    #[rstest]
    #[case("Microsoft", "21.0.9", "Hotspot", true)]
    #[case("Eclipse Adoptium", "1.8.0_392", "Hotspot", true)]
    #[case("Temurin", "1.8.0_392", "Hotspot", true)]
    #[case("Eclipse Adoptium", "21.0.9", "Hotspot", false)]
    #[case("Microsoft", "22.0.1", "Hotspot", false)]
    #[case("Microsoft", "21.0.9", "Openj9", false)]
    fn test_certified(
        #[case] vendor: &str,
        #[case] version: &str,
        #[case] variant: &str,
        #[case] certified: bool,
    ) {
        let release = format!(
            "IMPLEMENTOR=\"{vendor}\"\nJAVA_RUNTIME_VERSION=\"x\"\nJAVA_VERSION=\"{version}\"\nJVM_VARIANT=\"{variant}\"\n"
        );
        assert_eq!(parse_release(&release).unwrap().is_certified(), certified);
    }

    #[test]
    fn test_parse_settings() {
        let settings = "Property settings:\n    java.vendor = IBM Corporation\n    java.version = 17.0.9\n    java.vm.name = Eclipse OpenJ9 VM\n\nopenjdk version \"17.0.9\"";
        assert_eq!(
            parse_settings(settings),
            Some(JdkInfo {
                major: 17,
                vendor: "IBM Corporation".to_string(),
                hotspot: false,
            })
        );
        assert_eq!(parse_settings("command not found"), None);
    }

    #[test]
    fn test_invalid_java_home_falls_back_to_path() {
        let from_path = which::which("java").ok();
        assert_eq!(find_java(Some("/no/such/jdk".into())), from_path);
        assert_eq!(find_java(Some("".into())), from_path);
        assert_eq!(find_java(None), from_path);
    }
}
