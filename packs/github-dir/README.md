One rule that keeps a repository's `.github/` directory to YAML.

| Rule | Enforces |
| :-- | :-- |
| `github-dir-yaml-only` | Every file under `.github/` is a `.yml` or `.yaml` file, or a legacy Markdown issue template under `.github/ISSUE_TEMPLATE/` (which GitHub reads only there). Scripts, other Markdown and `CODEOWNERS` live elsewhere. |

The pack takes no parameters.
