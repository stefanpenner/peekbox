# help handoff

Branch: help-e2e
Base: 1603a9b6c7160a26e7ca1a39dd3a61d47dce60ce
Tip: 65c4309d0d76f59421a2509fd09ec1355e222ad4
This file is the branch tip commit. Its parent is the tip above.

`--help` and `-h` print usage and exit 0. A missing argument still exits 1. Any other argument is still the TOML config path. The process does not open `--help` or `-h` as a file.

Tests:
- help_flags_return_usage_and_success
- missing_argument_is_still_an_error
- other_argument_is_the_config_path

Test command: rustcheck crates/peekbox --clippy
Result: PASS fmt ok · clippy ok · test ok

Code-taste grade: gold
Fail marks: none

Spine: the process reads one argument. It prints usage, or it opens the config and serves.

Hot files: none

| file | isolate | perf | read | note |
| crates/peekbox/src/main.rs | gold | gold | gold | help returns before the process opens a file |

```
crates/peekbox/src/main.rs
L0 main
L1   answer core
L1   serve_config
L2     serve core
L1   fail
```

Leaks: none
