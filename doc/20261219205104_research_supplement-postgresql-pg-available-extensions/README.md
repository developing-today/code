# Research Supplement: PostgreSQL `pg_available_extensions` System View

- **Track / Cells**: Track H (`H544-H546`)
- **Batch**: `21513-b411` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL Documentation: `pg_available_extensions`](https://www.postgresql.org/docs/current/view-pg-available-extensions.html)

## Overview

The read-only `pg_available_extensions` system view lists all PostgreSQL extensions currently available for installation on the server, serving as the discovery companion to the `pg_extension` system catalog (which lists extensions already installed in the current database).

## View Schema

| Column              | Type   | Description                                                                                                                                        |
| ------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `name`              | `name` | Extension name                                                                                                                                     |
| `default_version`   | `text` | Name of the default version, or `NULL` if none is specified                                                                                        |
| `installed_version` | `text` | Currently installed version of the extension, or `NULL` if not installed                                                                           |
| `location`          | `text` | Installation location: `$system` for the standard system location, or the full path from `extension_control_path` GUC (visible only to superusers) |
| `comment`           | `text` | Comment string from the extension's control file                                                                                                   |

## Operational and Specification Takeaways

1. **Privilege-Scoped Path Disclosure**: Restricting `location` visibility to superusers prevents non-privileged roles from enumerating host filesystem paths configured in `extension_control_path`.
2. **Pre-Flight Migration Checks**: Automated schema-migration runners can query `pg_available_extensions` before executing `CREATE EXTENSION` to verify both availability and `default_version` vs `installed_version` drift.
