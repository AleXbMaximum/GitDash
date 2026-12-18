#!/bin/zsh
# Run the Debug-only scripted UI from check:all against disposable, offline Git fixtures.
set -euo pipefail
root="${0:A:h:h:h:h}"
app="$root/mac/.generated/DerivedData/Build/Products/Debug/GitDash.app/Contents/MacOS/GitDash"
if [[ ! -x "$app" ]] || ! grep -qa 'GITDASH_NATIVE_SCRIPT' "$app"; then
  print -u2 "Run npm run check:all in app/ first to prepare the Debug app."
  exit 1
fi
demo=$(mktemp -d /private/tmp/gitdash-demo.XXXXXXXX)
print -r -- "Screenshots: $demo/shots"
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
export GIT_AUTHOR_NAME="Jamie Lee" GIT_AUTHOR_EMAIL="jamie@example.invalid"
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
export GITDASH_NATIVE_FOLDER="$demo/Workspace/Projects" GITDASH_NATIVE_DATA="$demo/Data" GITDASH_NATIVE_WIDTH=1200
mkdir -p "$GITDASH_NATIVE_FOLDER" "$GITDASH_NATIVE_DATA"
sample() (
  local owner=$1 name=$2 branch=$3 ahead=$4 behind=$5 age=$6
  local folder="$GITDASH_NATIVE_FOLDER/$name"
  git init -q --initial-branch="$branch" "$folder"
  cd "$folder"
  git remote add origin "git@git.example.org:$owner/$name.git"
  mkdir -p src
  print -r -- "# $name" > README.md
  cat > src/theme.ts <<'CODE'
export const theme = {
  colors: {
    canvas: "#101419",
    accent: "#5395e3",
    muted: "#88929d",
  },
  radius: 4,
  spacing: 8,
};
CODE
  git add README.md src/theme.ts
  export GIT_COMMITTER_DATE="$(date -v-${age}M -R)" GIT_AUTHOR_DATE="$(date -v-${age}M -R)"
  git commit -qm 'Set up the project and base theme'
  local remote=$(git rev-parse HEAD)
  for ((i = 1; i <= behind; i++)); do
    remote=$(git commit-tree 'HEAD^{tree}' -p "$remote" -m "Update documentation, part $i")
  done
  git update-ref "refs/remotes/origin/$branch" "$remote"
  git branch --set-upstream-to="origin/$branch" >/dev/null
  for ((i = 1; i <= ahead; i++)); do
    git commit -q --allow-empty -m "Refine navigation and keyboard focus"
  done
  touch .git/FETCH_HEAD
  case "$name" in
    canvas-kit)
      sed -i '' -e 's/#5395e3/#68a9ff/' -e 's/radius: 4/radius: 8/' -e '/spacing:/a\
  motion: { duration: 180, easing: "ease-out" },
' src/theme.ts
      print -r -- 'export { theme } from "./theme";' > src/index.ts
      git add src/index.ts
      print -r -- '## Design tokens' >> README.md
      print -r -- 'export const compact = { spacing: 4 };' > src/compact.ts ;;
    web-console|docs-site)
      print -r -- 'New keyboard shortcuts' >> README.md
      print -r -- '# Release notes' > CHANGELOG.md ;;
    cli-tools)
      print -r -- 'Work in progress' >> README.md
      git stash push -qm 'Prepare the next release' ;;
  esac
)
sample northstar canvas-kit feature/theme 2 0 14
sample northstar api-gateway main 0 3 48
sample northstar cli-tools main 0 0 82
sample northstar docs-site main 0 1 165
sample northstar web-console develop 0 0 235
sample orbit analytics main 3 0 320
sample orbit desktop main 0 0 1400
sample orbit mobile-app release/2.0 0 2 1800
sample orbit sync-service main 1 0 3640
# AppKit's bitmap cache omits the glass backdrop. Capture just this process's own
# window after each scripted step, never the desktop or a running production app.
export GITDASH_NATIVE_SCRIPT='activate;wait:3;shot:list-ready;wait:3;layout:cards;shot:cards-ready;wait:3;layout:list;open:canvas-kit;focus:theme.ts;shot:changes-ready;wait:3;close;quit'
"$app" &
pid=$!
trap 'kill -TERM "$pid" 2>/dev/null || true' EXIT
for scene in list cards changes; do
  marker="$demo/shots/$scene-ready.png"
  for i in {1..150}; do
    [[ -s "$marker" ]] && break
    kill -0 "$pid"
    sleep 0.1
  done
  test -s "$marker"
  wid=$(swift "$root/tools/builder/package/window.swift" "$pid" "$scene")
  [[ "$wid" = <1-> ]] || exit 1
  screencapture -x -o -l "$wid" "$demo/shots/$scene.png"
done
