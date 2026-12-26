//! Drop-in replacement for `java` that tunes the JVM for the container or virtual machine,
//! compatible with Azure Command Launcher for Java: <https://learn.microsoft.com/java/jaz/overview>

mod java;
mod options;
mod resources;
mod tuning;

use dotenvx_rs::dotenvx;
use java::JdkInfo;
use options::{LauncherArgs, is_tuning_flag, split_variable};
use resources::Resources;
use std::borrow::Cow;
use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

const HELP: &str = "\
jaz launches java with JVM tuning for the current container or virtual machine.

Usage: jaz [java options and arguments], such as `jaz -jar app.jar`

All arguments are passed to java. jaz itself is configured with environment variables:

  JAZ_HELP=1                Print this help and exit with code 0
  JAZ_PRINT_VERSION=1       Print the jaz version and exit with code 0
  JAZ_DRY_RUN=1             Print the java command without running it and exit with code 1
  JAZ_BYPASS=1              Launch java without any tuning
  JAZ_IGNORE_USER_TUNING=1  Tune the JVM even if there are tuning flags (-X*, -XX*) from the user
  JAZ_EXIT_WITHOUT_FLUSH=1  Accepted for compatibility: this jaz has no telemetry to flush

java is $JAVA_HOME/bin/java, or java from PATH. Variables are also loaded from .env files.";

/// Launch java and return the exit code. On Unix it only returns if java wasn't launched.
pub fn run() -> i32 {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    // .env load with dotenvx
    dotenvx::dotenv().ok();

    if is_enabled("JAZ_HELP") {
        println!("{HELP}");
        return 0;
    }
    if is_enabled("JAZ_PRINT_VERSION") {
        println!("jaz {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    let Some(java) = java::find_java(env::var_os("JAVA_HOME")) else {
        eprintln!("jaz: ERROR: java not found. Please set JAVA_HOME or add java to PATH.");
        return 127;
    };
    let plan = if is_enabled("JAZ_BYPASS") {
        LaunchPlan::untuned(args)
    } else {
        let jdk = java::detect_jdk(&java);
        if !jdk.as_ref().is_some_and(JdkInfo::is_certified) {
            eprintln!(
                "jaz: WARNING: Detected a version of Java that has not been certified by jaz."
            );
        }
        match (jdk, resources::detect()) {
            (Some(jdk), Some(resources)) if jdk.major >= 8 => LaunchPlan::tuned(
                args,
                &JavaVariables::from_env(),
                &jdk,
                &resources,
                is_enabled("JAZ_IGNORE_USER_TUNING"),
            ),
            _ => LaunchPlan::untuned(args),
        }
    };
    if is_enabled("JAZ_DRY_RUN") {
        println!("{}", plan.display(&java));
        return 1;
    }
    launch(plan.command(&java))
}

fn is_enabled(name: &str) -> bool {
    env::var(name).is_ok_and(|value| value == "1")
}

/// Options that java reads from the environment.
#[derive(Default)]
struct JavaVariables {
    java_tool_options: String,
    jdk_java_options: String,
    /// `_JAVA_OPTIONS`, which wins over the command line
    java_options: String,
}

impl JavaVariables {
    fn from_env() -> Self {
        let get = |name| {
            env::var_os(name)
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        JavaVariables {
            java_tool_options: get("JAVA_TOOL_OPTIONS"),
            jdk_java_options: get("JDK_JAVA_OPTIONS"),
            java_options: get("_JAVA_OPTIONS"),
        }
    }
}

#[derive(Debug, PartialEq)]
struct LaunchPlan {
    args: Vec<OsString>,
    /// New value of `_JAVA_OPTIONS`, if it has to change
    java_options: Option<String>,
}

impl LaunchPlan {
    fn untuned(args: Vec<OsString>) -> Self {
        LaunchPlan {
            args,
            java_options: None,
        }
    }

    fn tuned(
        args: Vec<OsString>,
        variables: &JavaVariables,
        jdk: &JdkInfo,
        resources: &Resources,
        ignore_user_tuning: bool,
    ) -> Self {
        // Java 8 has neither JDK_JAVA_OPTIONS nor @argfiles
        let mut expand_argfiles = jdk.major >= 9;
        let mut user_options = split_variable(&variables.java_tool_options);
        if jdk.major >= 9 {
            let options = split_variable(&variables.jdk_java_options);
            let parsed = LauncherArgs::parse(&options, expand_argfiles);
            expand_argfiles = parsed.expand_argfiles;
            user_options.extend(parsed.options);
        }
        let texts: Vec<Cow<str>> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        let launcher_args = LauncherArgs::parse(&texts, expand_argfiles);
        user_options.extend_from_slice(&launcher_args.options);
        let last_options = split_variable(&variables.java_options);
        user_options.extend_from_slice(&last_options);

        let has_tuning = |options: &[String]| options.iter().any(|o| is_tuning_flag(o));
        if !has_tuning(&user_options) {
            let flags = tuning::tuning_flags(jdk, resources, None);
            let args = flags.into_iter().map(OsString::from).chain(args).collect();
            return LaunchPlan::untuned(args);
        }
        if !ignore_user_tuning {
            return LaunchPlan::untuned(args);
        }
        // keep the flags of the user, and add ours at the last place that the JVM looks at
        let flags = tuning::tuning_flags(jdk, resources, Some(&user_options));
        if has_tuning(&last_options) {
            let java_options = format!("{} {}", variables.java_options, flags.join(" "));
            return LaunchPlan {
                args,
                java_options: Some(java_options),
            };
        }
        LaunchPlan::untuned(launcher_args.append_options(&args, &flags))
    }

    fn command(&self, java: &Path) -> Command {
        let mut command = Command::new(java);
        command.args(&self.args);
        if let Some(java_options) = &self.java_options {
            command.env("_JAVA_OPTIONS", java_options);
        }
        command
    }

    /// The command for a shell
    fn display(&self, java: &Path) -> String {
        let quote = |text: &str| match shlex::try_quote(text) {
            Ok(quoted) => quoted.into_owned(),
            Err(_) => text.to_string(),
        };
        let variable = self.java_options.iter();
        variable
            .map(|options| format!("_JAVA_OPTIONS={}", quote(options)))
            .chain([quote(&java.to_string_lossy())])
            .chain(self.args.iter().map(|arg| quote(&arg.to_string_lossy())))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Replace this process with java: signals, standard streams, the PID and the exit code are then
/// those of java itself, without anything to relay.
#[cfg(unix)]
fn launch(mut command: Command) -> i32 {
    use std::os::unix::process::CommandExt;
    let error = command.exec();
    launch_error(&command, &error)
}

#[cfg(not(unix))]
fn launch(mut command: Command) -> i32 {
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => launch_error(&command, &error),
    }
}

fn launch_error(command: &Command, error: &std::io::Error) -> i32 {
    let java = command.get_program().to_string_lossy();
    eprintln!("jaz: ERROR: failed to launch {java}: {error}");
    126
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn plan(
        args: &str,
        variables: JavaVariables,
        major: u32,
        ignore_user_tuning: bool,
    ) -> LaunchPlan {
        let jdk = JdkInfo {
            major,
            vendor: "Microsoft".to_string(),
            hotspot: true,
        };
        let resources = Resources {
            memory: 4 << 30,
            cpus: 2,
            memory_limited: true,
        };
        let args = args.split(' ').map(OsString::from).collect();
        LaunchPlan::tuned(args, &variables, &jdk, &resources, ignore_user_tuning)
    }

    #[rstest]
    #[case::tuned(
        "-jar app.jar -Xmx1g",
        false,
        "java -Xmx3072m -Xms3072m -XX:+UseParallelGC -jar app.jar -Xmx1g"
    )]
    #[case::other_flags(
        "-Xlog:gc -javaagent:a.jar Main",
        false,
        "java -Xmx3072m -Xms3072m -XX:+UseParallelGC -Xlog:gc -javaagent:a.jar Main"
    )]
    #[case::user_tuning("-Xss1m -jar app.jar", false, "java -Xss1m -jar app.jar")]
    #[case::ignore_user_tuning(
        "-Xmx1g -XX:+UseZGC -jar app.jar",
        true,
        "java -Xmx1g -XX:+UseZGC -Xmx3072m -Xms3072m -XX:-UseZGC -XX:+UseParallelGC -jar app.jar"
    )]
    fn test_command_line(#[case] args: &str, #[case] ignore: bool, #[case] expected: &str) {
        let plan = plan(args, JavaVariables::default(), 21, ignore);
        assert_eq!(plan.display(Path::new("java")), expected);
    }

    #[rstest]
    #[case("-Xmx1g", "", "", 21, false)]
    #[case("", "-Xmx1g", "", 21, false)]
    #[case("", "", "-Xmx1g", 21, false)]
    #[case("-Da=b", "-Da=b", "-Da=b", 21, true)]
    #[case("", "-Xmx1g", "", 8, true)]
    fn test_variables(
        #[case] java_tool_options: &str,
        #[case] jdk_java_options: &str,
        #[case] java_options: &str,
        #[case] major: u32,
        #[case] tuned: bool,
    ) {
        let variables = JavaVariables {
            java_tool_options: java_tool_options.to_string(),
            jdk_java_options: jdk_java_options.to_string(),
            java_options: java_options.to_string(),
        };
        let plan = plan("Main", variables, major, false);
        assert_eq!(plan.args.len() > 1, tuned);
        assert_eq!(plan.java_options, None);
    }

    #[test]
    fn test_ignore_user_tuning_in_last_variable() {
        let variables = JavaVariables {
            java_options: "-Xmx1g".to_string(),
            ..Default::default()
        };
        let plan = plan("Main", variables, 21, true);
        assert_eq!(
            plan.display(Path::new("java")),
            "_JAVA_OPTIONS='-Xmx1g -Xmx3072m -Xms3072m -XX:+UseParallelGC' java Main"
        );
    }
}
