---
reasonCode: package-script-leaves-its-package
nextAction: Declare the other package as a dependency and run a command it installs, or move the file the script runs into this package. A script that needs a build names it in this package's `turbo.json`.
---

# A package script runs its own files or a command it declares

Turbo builds its graph from declared dependencies. A script that names a parent
folder, asks git for the repository root, starts `turbo` or selects another
package reads something that graph does not show, so a cached pass can be stale
and the merge queue never picks the package a change breaks.
The root `package.json` owns no package and is not judged.

```grit
language json

multifile {
  file($name, $body) where {
    $name <: r".*/package\.json",
    $body <: contains `"scripts": $scripts` where {
      $scripts <: contains string() as $command where {
        $command <: or {
          r".*(?:^|[\s\"'=:(/])\.\.(?:[/\s\"';&|)]|$).*",
          r".*\brev-parse\b[^;&|]*\s--(?:show-toplevel|show-cdup|git-dir|git-common-dir|absolute-git-dir)\b.*",
          r".*(?:^|[\s\"';&|(/])turbo\s.*",
          r".*\b(?:pnpm|npm|yarn|bun)\b[^;&|]*\s(?:--filter|-F|-r|--recursive|-C|--dir|--cwd|--prefix|-w|--workspace-root)(?:[\s=]|\").*"
        }
      }
    }
  }
}
```
