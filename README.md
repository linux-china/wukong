Wukong - Java Toolchain with Rust
====================================
Wukong is a Java toolchain written with Rust.

# Why write a Java toolchain with Rust?

- Startup time matters: Rust is fast, and Java takes ages to start.
- No environment dependencies: No need to install JDK with different versions.
- Binary file size matters: small size, easy to distribute. GraalVM native-image is not small enough.

# Get started

- Install: `cargo binstall wukong`. Please run `cargo install cargo-binstall` first.
- JBang-rs: Run Java code `~/.cargo/bin/jbang --help`
- SDKMAN-rs: Manage JDK and tools `~/.cargo/bin/sdk --help`
- Maven Central Search: Artifact search `~/.cargo/bin/mcs --help`
- JAR file analyzer: artifact analyzer `~/.cargo/bin/jarviz --help`
- Maven Toolchains: `~/.cargo/bin/mt --help`
- jenv-rs: `~/.cargo/bin/jenv --help`
- jaz: launch Java with JVM tuning `~/.cargo/bin/jaz -jar app.jar`

# Java Toolchains

- JBang(Java): https://www.jbang.dev/
- SDKMAN(bash): https://sdkman.io/
- jenv(bash): https://github.com/jenv/jenv
- Maven Toolchains CLI: https://maven.apache.org/guides/mini/guide-using-toolchains.html
- Maven Central Search: https://search.maven.org/
- JAR file analyzer: https://github.com/kordamp/jarviz
- jaz: https://learn.microsoft.com/en-us/java/jaz/overview
- gav: Maven dependency manager
  with [dependency plugin 3.11+](https://maven.apache.org/plugins/maven-dependency-plugin/examples/managing-dependencies.html)

# SDKMAN-rs

Please add `eval $(~/.cargo/bin/sdk init)` to your shell profile.

### enhancements

* CI friendly: `sdk install -y java` for auto-install
* Silent mode: `sdk -q install java`
* Major version support(Temurin by default): `sdk install java 21`, `sdk use java 21`

### Difference

* use version: `eval $(sdk use java 21)`

# Maven Toolchains CLI

- jdks: list all installed JDKs
- vendors: list all vendors and available JDK versions.
- list: list JDKs from `~/.m2/toolchains.xml`
- add: add JDK into `~/.m2/toolchains.xml`
- remove: remove JDK from `~/.m2/toolchains.xml`

### Add JDK

- list all vendors and jdk versions: `mt vendors`
- `mt add 21`: add JDK 21 from `$HOME/.jbang/cache/jdks/21`
- `mt add 17.0.4-tem`: add JDK from `$HOME/.sdk/candidates/java/17.0.4-tem`
- `mt add /path/to/java-home`: add JDK from `/path/to/java-home`

# gav

`gav` is a Maven dependency manager
with [dependency plugin 3.11+](https://maven.apache.org/plugins/maven-dependency-plugin/examples/managing-dependencies.html)

commands:

- add: `gav add <gav>` or `gav add --test <gav>`
- remove: `gav remove <gav>`
- dependencies: `gav tree`

Examples:

- Add JUnit dependency: `gav add --test org.junit.jupiter:junit-jupiter:6.1.2`
- Add Spring Boot BOM: `gav add --bom org.springframework.boot:spring-boot-dependencies:4.1.0`

# jarviz

`jarviz` is a JAR file analyzer written in Rust, and inspired by [kordamp/jarviz](https://github.com/kordamp/jarviz).

- bytecode matric: `jarviz bytecode matrix`
- bytecode show: `jarviz bytecode show --pom`
- entries list: `jarviz entries list --file=path/to/jarfile.jar`
- services list: `jarviz services list --pom`

# jaz

`jaz` is a drop-in replacement for `java` that tunes the JVM for the current container or virtual machine, compatible
with [Azure Command Launcher for Java](https://learn.microsoft.com/en-us/java/jaz/overview):
replace `java -jar app.jar` with `jaz -jar app.jar`.

- All arguments are passed to `$JAVA_HOME/bin/java`, or to `java` from `PATH`.
- Memory and CPU limits are detected from cgroup v1/v2. Tuning is for Linux only: on other systems `jaz` just launches
  `java`.
- On Linux and macOS `java` replaces the `jaz` process, so signals, stdin/stdout/stderr and the exit code are untouched.
- `.env` support with dotenvx

`jaz` is configured with environment variables:

| Variable                   | Description                                                                     |
|----------------------------|---------------------------------------------------------------------------------|
| `JAZ_HELP=1`               | Print the help and exit with code `0`                                           |
| `JAZ_PRINT_VERSION=1`      | Print the version and exit with code `0`                                        |
| `JAZ_DRY_RUN=1`            | Print the `java` command without running it and exit with code `1`              |
| `JAZ_BYPASS=1`             | Launch `java` without any tuning                                                |
| `JAZ_IGNORE_USER_TUNING=1` | Tune the JVM even if there are tuning flags from the user, which are overridden |
| `JAZ_EXIT_WITHOUT_FLUSH=1` | Accepted for compatibility, without effect: this `jaz` has no telemetry         |

### JVM tuning

By default, `jaz` adds nothing if there is already a tuning flag (`-X*`, `-XX*`) on the command line, in an @argfile, or
in `JAVA_TOOL_OPTIONS`, `JDK_JAVA_OPTIONS`, `_JAVA_OPTIONS`. `-Xlog:*`, `-XX:ErrorFile`, `-XX:*HeapDump*` and
`-XX:+*OnOutOfMemoryError` are [not tuning flags](https://learn.microsoft.com/en-us/java/jaz/faq).

Microsoft doesn't publish the flags chosen by Azure jaz, so they may differ from the flags below, which are based on its
[guidance for Java in containers](https://learn.microsoft.com/en-us/azure/developer/java/containers/overview):

| Flag   | Value                                                                                             |
|--------|---------------------------------------------------------------------------------------------------|
| `-Xmx` | 75% of the memory, or down to 50% in small containers to leave 256 MB for non-heap memory         |
| `-Xms` | Same as `-Xmx` if there is a container memory limit                                               |
| GC     | `SerialGC` for 1 CPU, `ParallelGC` for 2+ CPUs and a heap up to 4 GB, `G1GC` for a heap over 4 GB |

Roadmap

- ⚙️ JVM configuration profiles
- 📦 AppCDS support
- 🔄 Continuous tuning
- 📊 Telemetry
- 📦 Leyden support

# direnv integration

Integration with [direnv](https://direnv.net/) by `sdk direnv init`:

- Java Home: `.java-version`, `.sdkmanrc`
- Aut candidate home and path for SDKMAN: `.sdkmanrc`

# References

* [SDKMAN CLI](https://github.com/sdkman/sdkman-cli-native): SDKMAN CLI Native with Rust
* [OneIO](https://github.com/bgpkit/oneio): all-in-one convenient IO library for Rust
* [startup-time](https://github.com/bdrung/startup-time): Measure startup time of different programming languages
* jbang(1): https://www.jbang.dev/documentation/guide/latest/cli/jbang.html
* [jaz](https://learn.microsoft.com/en-us/java/jaz/overview): a lightweight utility that simplifies how Java developers
  run their applications on Azure

