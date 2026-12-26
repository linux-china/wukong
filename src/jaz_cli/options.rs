//! Understand Java options the way the `java` launcher and the JVM do: where the application
//! arguments start, what comes from @argfiles, and which options tune the JVM.

use std::ffi::OsString;

/// Launcher options whose value is the next argument.
const OPTIONS_WITH_VALUE: [&str; 18] = [
    "-cp",
    "-classpath",
    "--class-path",
    "-p",
    "--module-path",
    "--upgrade-module-path",
    "--add-modules",
    "--enable-native-access",
    "--limit-modules",
    "--add-exports",
    "--add-opens",
    "--add-reads",
    "--patch-module",
    "-d",
    "--describe-module",
    "--source",
    "-m",
    "--module",
];

/// The tuning flag rules of Azure jaz: <https://learn.microsoft.com/java/jaz/faq>
pub fn is_tuning_flag(option: &str) -> bool {
    if !option.starts_with("-X") {
        return false;
    }
    // ^-Xlog.+$
    if option.strip_prefix("-Xlog").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    let Some(flag) = option.strip_prefix("-XX:") else {
        return true;
    };
    let switch = flag.strip_prefix(['+', '-']);
    // ^-XX:ErrorFile=.*$
    let error_file = flag.starts_with("ErrorFile=");
    // ^-XX:[+-]?HeapDump.*$
    let heap_dump = switch.unwrap_or(flag).starts_with("HeapDump");
    // ^-XX:[+-].*OnOutOfMemoryError$
    let on_oom = switch.is_some_and(|name| name.ends_with("OnOutOfMemoryError"));
    !(error_file || heap_dump || on_oom)
}

/// Split `JAVA_TOOL_OPTIONS` and the like: white space separates options unless it is quoted.
pub fn split_variable(content: &str) -> Vec<String> {
    let mut options = vec![];
    let mut option: Option<String> = None;
    let mut quote = None;
    for c in content.chars() {
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && (c == '"' || c == '\'') {
            quote = Some(c);
            option.get_or_insert_default();
        } else if quote.is_none() && c.is_ascii_whitespace() {
            options.extend(option.take());
        } else {
            option.get_or_insert_default().push(c);
        }
    }
    options.extend(option);
    options
}

/// Split the content of an @argfile, see "java Command-Line Argument Files" in the JDK docs.
fn split_argfile(content: &str) -> Vec<String> {
    let mut args = vec![];
    let mut arg: Option<String> = None;
    let mut quote = None;
    let mut chars = content.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' | '\r' => {
                // an open quote ends with its line
                quote = None;
                args.extend(arg.take());
            }
            ' ' | '\t' | '\x0c' if quote.is_none() => args.extend(arg.take()),
            '#' if quote.is_none() => {
                // like the launcher, drop the argument that the comment is attached to
                arg = None;
                while chars.next_if(|c| *c != '\n' && *c != '\r').is_some() {}
            }
            '\\' if quote.is_some() => match chars.next() {
                // the line continues with its first non-blank character
                Some('\n' | '\r') => {
                    while chars.next_if(|c| " \t\n\r\x0c".contains(*c)).is_some() {}
                }
                Some(escaped) => arg.get_or_insert_default().push(match escaped {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'f' => '\x0c',
                    other => other,
                }),
                None => {}
            },
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                arg.get_or_insert_default();
            }
            _ if quote == Some(c) => quote = None,
            _ => arg.get_or_insert_default().push(c),
        }
    }
    args.extend(arg);
    args
}

#[derive(Debug)]
struct Token {
    text: String,
    /// Index of the argument that it comes from
    source: usize,
    from_argfile: bool,
    /// Would be taken for an @argfile on the command line
    needs_escape: bool,
}

/// Arguments of the `java` launcher with expanded @argfiles.
#[derive(Debug, Default)]
pub struct LauncherArgs {
    /// Everything before the application arguments, including the main class
    tokens: Vec<Token>,
    /// Index of the main class, JAR file, or module in `tokens`
    main: Option<usize>,
    /// JVM and launcher options, without their separate values
    pub options: Vec<String>,
    /// Whether @argfiles are still expanded after these arguments
    pub expand_argfiles: bool,
}

impl LauncherArgs {
    pub fn parse<S: AsRef<str>>(args: &[S], expand_argfiles: bool) -> Self {
        let mut parsed = LauncherArgs {
            expand_argfiles,
            ..Default::default()
        };
        let mut expects_value = false;
        for (source, arg) in args.iter().enumerate() {
            if parsed.main.is_some() {
                break;
            }
            let arg = arg.as_ref();
            let name = arg.strip_prefix('@').filter(|name| !name.is_empty());
            match name {
                Some(name) if parsed.expand_argfiles && name.starts_with('@') => {
                    parsed.add(name.to_string(), source, false, &mut expects_value);
                }
                Some(name) if parsed.expand_argfiles => {
                    // java reports the error if it can't be read
                    let content = std::fs::read(name).unwrap_or_default();
                    for token in split_argfile(&String::from_utf8_lossy(&content)) {
                        parsed.add(token, source, true, &mut expects_value);
                    }
                }
                _ => parsed.add(arg.to_string(), source, false, &mut expects_value),
            }
        }
        parsed
    }

    fn add(&mut self, text: String, source: usize, from_argfile: bool, expects_value: &mut bool) {
        let in_launcher_args = self.main.is_none();
        let needs_escape = in_launcher_args && self.expand_argfiles && text.starts_with('@');
        if in_launcher_args {
            let is_value = std::mem::replace(expects_value, false);
            let after_module = self
                .tokens
                .last()
                .is_some_and(|t| t.text == "-m" || t.text == "--module");
            if is_value && !after_module {
                // the value of the previous option
            } else if after_module || !text.starts_with('-') || text.starts_with("--module=") {
                self.main = Some(self.tokens.len());
            } else {
                *expects_value = OPTIONS_WITH_VALUE.contains(&text.as_str());
                self.expand_argfiles &= text != "--disable-@files";
                self.options.push(text.clone());
            }
        }
        self.tokens.push(Token {
            text,
            source,
            from_argfile,
            needs_escape,
        });
    }

    /// Insert options after all other options, so that they win. `args` are the parsed arguments.
    pub fn append_options(&self, args: &[OsString], options: &[String]) -> Vec<OsString> {
        let options = options.iter().map(OsString::from);
        let Some(mut position) = self.main else {
            return args.iter().cloned().chain(options).collect();
        };
        // don't separate -jar and -m from their value
        if position > 0 && ["-jar", "-m", "--module"].contains(&&*self.tokens[position - 1].text) {
            position -= 1;
        }
        let Token {
            source,
            from_argfile,
            ..
        } = self.tokens[position];
        let mut result = args[..source].to_vec();
        if from_argfile {
            // options go in the middle of the @argfile: replace it with its content
            let expand = |tokens: &[Token]| {
                let tokens = tokens.iter().filter(|t| t.source == source);
                tokens
                    .map(|t| {
                        if t.needs_escape {
                            format!("@{}", t.text)
                        } else {
                            t.text.clone()
                        }
                    })
                    .map(OsString::from)
                    .collect::<Vec<_>>()
            };
            result.extend(expand(&self.tokens[..position]));
            result.extend(options);
            result.extend(expand(&self.tokens[position..]));
            result.extend_from_slice(&args[source + 1..]);
        } else {
            result.extend(options);
            result.extend_from_slice(&args[source..]);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("-Xmx1g", true)]
    #[case("-Xint", true)]
    #[case("-XX:+UseZGC", true)]
    #[case("-XX:MaxRAMPercentage=75", true)]
    #[case("-XX:OnOutOfMemoryError=reboot", true)]
    #[case("-Xlog", true)]
    #[case("-Xlog:gc*", false)]
    #[case("-Xloggc:gc.log", false)]
    #[case("-XX:ErrorFile=/tmp/err.log", false)]
    #[case("-XX:+HeapDumpOnOutOfMemoryError", false)]
    #[case("-XX:HeapDumpPath=/tmp", false)]
    #[case("-XX:+ExitOnOutOfMemoryError", false)]
    #[case("-XX:-CrashOnOutOfMemoryError", false)]
    #[case("-javaagent:agent.jar", false)]
    #[case("-Dkey=-Xmx1g", false)]
    #[case("--add-opens", false)]
    fn test_is_tuning_flag(#[case] option: &str, #[case] expected: bool) {
        assert_eq!(is_tuning_flag(option), expected);
    }

    #[test]
    fn test_split_variable() {
        assert_eq!(
            split_variable(" -Xmx1g\t-Dx='a \"b' \"-Dy=c d\"e  '' "),
            ["-Xmx1g", "-Dx=a \"b", "-Dy=c de", ""]
        );
        assert!(split_variable("  ").is_empty());
    }

    #[test]
    fn test_split_argfile() {
        let content = "# comment\n-Dx=\"a b\\\\c\" -Dy=1#tail\r\n\"-Dz=one\\\n   two\"\n-cp C:\\lib 'open quote\n-Xmx1g";
        assert_eq!(
            split_argfile(content),
            [
                "-Dx=a b\\c",
                "-Dz=onetwo",
                "-cp",
                "C:\\lib",
                "open quote",
                "-Xmx1g"
            ]
        );
    }

    #[rstest]
    #[case("-Xmx1g -jar app.jar -Xms1g", "-Xmx1g -jar")]
    #[case("-jar -Xmx1g app.jar -Xms1g", "-jar -Xmx1g")]
    #[case("-cp -Xlib -Da=b Main -Xmx1g", "-cp -Da=b")]
    #[case("--module-path mods -m app/Main -Xmx1g", "--module-path -m")]
    #[case("-Da=b --module=app/Main -Xmx1g", "-Da=b")]
    #[case("--source 21 Main.java -Xmx1g", "--source")]
    #[case("@@name -Xmx1g", "")]
    #[case("-version", "-version")]
    fn test_options(#[case] args: &str, #[case] expected: &str) {
        let args: Vec<&str> = args.split(' ').collect();
        let parsed = LauncherArgs::parse(&args, true);
        assert_eq!(parsed.options.join(" "), expected);
    }

    #[rstest]
    #[case("-Xmx1g -jar app.jar -Xms1g", "-Xmx1g NEW -jar app.jar -Xms1g")]
    #[case("-jar -Xmx1g app.jar a", "-jar -Xmx1g NEW app.jar a")]
    #[case("-Xmx1g -m app/Main a", "-Xmx1g NEW -m app/Main a")]
    #[case("-Xmx1g --module=app/Main a", "-Xmx1g NEW --module=app/Main a")]
    #[case("-Xmx1g -cp lib Main a", "-Xmx1g -cp lib NEW Main a")]
    #[case("-Xmx1g -version", "-Xmx1g -version NEW")]
    fn test_append_options(#[case] args: &str, #[case] expected: &str) {
        assert_eq!(append(args, true), expected);
    }

    #[test]
    fn test_argfiles() {
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let options = dir.join(format!("wukong-jaz-{pid}-options.txt"));
        let app = dir.join(format!("wukong-jaz-{pid}-app.txt"));
        std::fs::write(&options, "-Xmx1g -cp").unwrap();
        std::fs::write(&app, "-Dx=y -cp @lib -jar app.jar @first").unwrap();
        let (options, app) = (options.to_str().unwrap(), app.to_str().unwrap());

        // the main class is outside of the argfile: keep it as is
        let args = format!("@{options} lib Main @{app}");
        assert_eq!(
            append(&args, true),
            format!("@{options} lib NEW Main @{app}")
        );
        // the main class is in the argfile
        assert_eq!(
            append(&format!("-Xint @{app} @second"), true),
            "-Xint -Dx=y -cp @@lib NEW -jar app.jar @first @second"
        );
        // no expansion for Java 8 or after --disable-@files
        assert_eq!(append(&format!("@{app} a"), false), format!("NEW @{app} a"));
        assert_eq!(
            append(&format!("--disable-@files @{app} a"), true),
            format!("--disable-@files NEW @{app} a")
        );
        std::fs::remove_file(options).unwrap();
        std::fs::remove_file(app).unwrap();
    }

    fn append(args: &str, expand_argfiles: bool) -> String {
        let args: Vec<&str> = args.split(' ').collect();
        let os_args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let result = LauncherArgs::parse(&args, expand_argfiles)
            .append_options(&os_args, &["NEW".to_string()]);
        let result: Vec<_> = result.iter().map(|a| a.to_string_lossy()).collect();
        result.join(" ")
    }
}
