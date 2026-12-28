# package-scripts

One rule that keeps a package's scripts inside the package.

| Rule | Refuses |
| :-- | :-- |
| `package-scripts-stay-home` | A package script that leaves its folder, asks git for the repository root, runs `turbo`, or selects another package through a package-manager flag. |

The pack takes no parameters.
