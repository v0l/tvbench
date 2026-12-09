# Command line

`tvbench` with no arguments starts the app. These arguments run a command and exit. They work with the app running, and they use `TVBENCH_CONFIG_DIR` when it is set.

| Command | Does |
|---|---|
| `tvbench config path` | prints the config directory |
| `tvbench config export` | prints the provider list as TOML, secrets left out |
| `tvbench config export --with-secrets` | adds a `[secrets]` table |
| `tvbench config import FILE` | replaces the provider list from a TOML file (`-` reads standard input), and stores a `[secrets]` table when present |
| `tvbench config get KEY` | prints a setting as JSON, or its default |
| `tvbench config set KEY VALUE` | stores a setting, the value is JSON or plain text |
| `tvbench config keys` | lists the setting keys |
| `tvbench db check` | integrity check, schema versions, file sizes and row counts of both databases |
| `tvbench db clear-cache` | empties `library.db`, leaves `config.db` alone |

`config get` and `config set` read secrets only for a key named `secret.NAME`. Unknown keys are refused. See [storage.md](storage.md) for the files.
