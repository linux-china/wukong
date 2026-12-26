# Unreleased

* jaz: JVM tuning(heap size and GC) from container/VM resources, compatible with [Azure Command Launcher for Java](https://learn.microsoft.com/en-us/java/jaz/overview)
* jaz: add `JAZ_HELP`, `JAZ_PRINT_VERSION`, `JAZ_DRY_RUN`, `JAZ_BYPASS`, `JAZ_IGNORE_USER_TUNING` support
* jaz: use `$JAVA_HOME/bin/java` first, then `java` from `PATH`
* jaz: replace the process with `java` on Linux/macOS to relay signals and exit code

# Version 0.3.5 (2026-09-27)

* Fixed bugs reported by LLM :) 

# Version 0.3.4 (2026-07-17)

* Add `gav` command for [Maven Managing Dependencies](https://maven.apache.org/plugins/maven-dependency-plugin/examples/managing-dependencies.html): `gav add <gav>`, `gav remove <gav>`, `gav tree`, 

# Version 0.3.3 (2026-05-24)

* Fix some bugs on Windows platform
* Add jbang.jar auto-download support

# Version 0.3.2 (2026-02-16)

* Fix params error for `jbang run`

# Version 0.3.1 (2026-01-18)

* Fix params error for `jbang run` 
* Add options fr `jbang build`
* Adjust color output for `mt`

# Version 0.3.0 (2025-07-17)

* Add `jarviz` for JAR file analysis

# Version 0.2.8 (2025-04-30)

* jbang-rs: add `DEEPSEEK_API_KEY` support to generate code from AI
* sdkman: add `sdk env update` to update Java version from env
* mcs-rs(Maven Central Search): add info sub command - `mcs info 'org.apache.commons:commons-lang3:3.17.0'`
* sdkman: add jdk alias for java - `sdk list jdk`

# Version 0.2.6 (2024-12-02)

* mcs-rs(Maven Central Search): initial version

# Version 0.2.5 (2024-11-12)

* sdkman-rs: fix `sdk install java 17`

# Version 0.2.4 (2024-10-29)

* sdkman-rs: add Java major version support: `sdk install java 17`, `sdk use java 17`
* maven-toolchain: extract vendor from Java version, such as `17.0.4-tem`

# Version 0.2.2 (2024-10-15)

* jbang-rs: implement `version` sub command
* jbang-rs: add `-V`, `-v` and `--version` options
* jbang-rs: implement `template` sub command
* jbang-rs: implement `completion` sub command

# Version 0.2.1 (2024-10-07)

* jbang-rs: implement `cache` with Rust, `jdk list --available`.
* jbang-rs: add jdk install for `jdk java-env`
* jbang-rs: OpenAI for `init` to generate code from AI
* sdkman: candidates auto-install from `.sdkmanrc`

# Version 0.2.0 (2024-09-25)

* jbang-rs: implement most of the commands. `build`, `run`, `export`, `info`, `cache`, `edit` are delegated to Java
  implementation.
* sdkman: implement commands and add `direnv` command
* jenv: implement commands
* mt(Maven Toolchains): initial version

# Version 0.1.3 (2024-09-19)

* jbang-rs: initial version
* sdkman: initial version
