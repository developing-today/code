# Research Supplement: PostgreSQL `pg_available_extension_versions` View (H535-H537)

- **Batch**: `21513-b405` (`offset-producer-seat`)
- **Track**: Track H (`H535-H537`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Sources**:
  - PostgreSQL Documentation, `pg_available_extension_versions`: https://www.postgresql.org/docs/current/view-pg-available-extension-versions.html
  - PostgreSQL Documentation, `pg_available_extensions`: https://www.postgresql.org/docs/current/view-pg-available-extensions.html
  - PostgreSQL Documentation, System Views Overview: https://www.postgresql.org/docs/current/views-overview.html

## 1. Specification Summary

The read-only system view **`pg_available_extension_versions`** enumerates the specific **extension versions** that are available for installation on a PostgreSQL server, complementing `pg_available_extensions` (one row per extension with default/installed version) and the `pg_extension` catalog (extensions currently installed in the active database).

## 2. Schema Columns and Operational Semantics

Key columns documented in PostgreSQL's `pg_available_extension_versions` reference:

- `installed` (`bool`): `true` if that specific extension version is currently installed in the database.
- `superuser` (`bool`): `true` if only superusers are allowed to install the extension (subject to the `trusted` flag).
- `trusted` (`bool`): `true` if non-superusers holding appropriate database privileges may install the extension even when `superuser` is `true`.
- `relocatable` (`bool`): `true` if the extension's objects can be relocated to another schema.
- `schema` (`name`): target schema name into which the extension must be installed, or `NULL` if partially or fully relocatable.
- `requires` (`name[]`): array of prerequisite extension names, or `NULL` if none are required.
- `location` (`text`): where the extension control file is located -- `$system` for the standard system directory, or the full path when discovered via the `extension_control_path` GUC. **Only superusers** can see this column's value.
- `comment` (`text`): description string sourced from the extension's control file.

## 3. Relevance to `developing-today/code`

- **Migration and Provisioning Preflight**: Automated database bootstrapper and test-harness scripts can query `pg_available_extension_versions` before running `CREATE EXTENSION` to verify exact version availability, `requires` dependencies, `trusted` non-superuser installability, and schema relocation constraints.
- **Least-Privilege Path Hiding**: Superuser-only visibility of `location` demonstrates a clean security boundary for exposing host filesystem paths (`extension_control_path`) without leaking server directory layout to unprivileged database roles.
