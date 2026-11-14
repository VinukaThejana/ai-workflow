# {{project}}: reading other branches

Each workspace clone stays on its base branch: sync, the CodeGraph index and spec pins all depend on that. Every other branch is still readable as `origin/<branch>`, because `aiwf sync` fetches them all. Read them **through git refs**; the clone's checkout stays on its base branch, and the guard refuses `checkout`, `switch` and `fetch`.

## Which branch is which environment

`{{docs}}/ARCHITECTURE.md` and its `architecture/` files record which branch deploys to which environment, and which environment serves real customers. Look it up there before you name a branch. "In production" means that branch, never the base branch.

## Commands

Run each in the repo's clone (`git -C {{workspace}}/<repo> …`).

| To find | Run |
|---|---|
| A file as it is on a branch | `git show origin/<branch>:<path>` |
| Where a pattern appears on a branch | `git grep -n "<pattern>" origin/<branch> -- <path>` |
| Which branches a change ever touched | `git log --all -S "<code>" --oneline -- <path>` |
| Which branches (environments) hold a commit | `git branch -r --contains <commit>` |
| What a branch has that another lacks | `git log --oneline origin/<base>..origin/<branch>` |
| How a file differs between two branches | `git diff origin/<a> origin/<b> -- <path>` |
| When and by which commit a line changed | `git log -L <start>,<end>:<path> origin/<branch>` |
| Branches by last activity | `git for-each-ref --sort=-committerdate --format="%(committerdate:short) %(refname:short)" refs/remotes/origin` |
| The commit a branch is at, and its date | `git log -1 --format="%h %cs %s" origin/<branch>` |

CodeGraph indexes only the base branch. Use it to find the code, then confirm the lines on the branch you're asked about with `git show` or `git grep`: the two can differ.

Narrow `--all` and `git grep` with `-- <path>` in repos with many branches; an unscoped search across hundreds of branches is slow.

## Reporting

- Name the branch and commit you read, with the commit date from `git log -1`. A claim about a branch holds only at that commit.
- Cite a line on another branch as `repo/path:line (origin/<branch> <short commit>)`. `aiwf citations` checks it at that commit; a plain `repo/path:line` is checked on the base branch.
- If `syncedAt` in `{{workspace}}/.aiwf/state.json` is older than the question needs (a bug reported today, a branch pushed an hour ago), say so, and sync first.
