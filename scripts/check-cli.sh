#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p cargo-manatan
export PATH="$PWD/target/debug:$PATH"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export MANATAN_KEY_DIR="$work/keys"
export CARGO_TARGET_DIR="${MANATAN_CLI_TEST_TARGET:-$work/build}"
cd "$work"
cargo manatan doctor
cargo manatan store types --json > types.json
python3 - <<'PYTHON'
import json
catalog = json.load(open("types.json"))
assert catalog["schema"] == 1
types = {entry["id"]: entry for entry in catalog["types"]}
assert types["deck"]["hosting"] == "central" and types["deck"]["sdk"] is None
assert types["audio"]["releaseFile"] == "store.mns"
assert types["flashcards"]["approval"] == "permissions"
assert types["dictionary"]["hosting"] == "repository" and types["dictionary"]["sdk"] is None
assert all(types[k]["approval"] == "publisher" for k in ("manga","video","novel"))
PYTHON
if cargo manatan new invalid --kind deck; then exit 1; fi
mkdir mock

# Storefronts use real Git against local repositories and a simulated Pages API.
export GIT_CONFIG_GLOBAL="$work/gitconfig" GIT_CONFIG_NOSYSTEM=1
git config --global url."file://$work/remotes/".insteadOf https://github.com/
for repo in demo voices library; do git init --quiet --bare "remotes/example/$repo.git"; done
cat > mock/pages.py <<'MOCK'
import base64, json, pathlib, subprocess, sys
root = pathlib.Path(__file__).parent
def handle(args):
    method, path, fields, rest = "GET", None, [], iter(args)
    for arg in rest:
        if arg == "--method": method = next(rest)
        elif arg == "-f": fields.append(next(rest).split("=", 1))
        else: path = arg
    _, owner, name, *tail = path.split("/")
    file = root / f"site-{name}.json"
    state = json.loads(file.read_text()) if file.exists() else {"repo": {"homepage": None, "description": None, "topics": ["books"]}, "writes": []}
    def missing():
        sys.exit("gh: Not Found (HTTP 404)")
    if method != "GET": state["writes"].append(f"{method} {'/'.join(tail)}")
    if tail == ["pages"]:
        if method == "POST":
            assert dict(fields) == {"build_type": "legacy", "source[branch]": "gh-pages", "source[path]": "/"}
            subprocess.run(["git", "--git-dir", root.parent / f"remotes/{owner}/{name}.git", "rev-parse", "--quiet", "--verify", "gh-pages"], check=True, stdout=subprocess.DEVNULL)
            state["pages"] = {"html_url": f"https://{owner}.github.io/{name}/", "build_type": "legacy", "source": {"branch": "gh-pages", "path": "/"}}
        result = state.get("pages") or missing()
    elif tail == []:
        if method == "PATCH": state["repo"].update(fields)
        result = state["repo"]
    elif tail == ["topics"]:
        state["repo"]["topics"] = [v for k, v in fields]
        result = {}
    elif tail == ["readme"]:
        text = state.get("readme")
        if text is None: missing()
        result = {"path": "README.md", "sha": "abc", "content": base64.encodebytes(text.encode()).decode()}
    else:
        assert tail == ["contents", "README.md"] and method == "PUT"
        assert ("sha" in dict(fields)) == ("readme" in state)
        state["readme"] = base64.b64decode(dict(fields)["content"]).decode()
        result = {}
    file.write_text(json.dumps(state))
    print(json.dumps(result))
    sys.exit()
MOCK
cat > mock/gh <<'MOCK'
#!/usr/bin/env python3
import sys, json, hashlib, pathlib
args=sys.argv[1:]
if args[0]=="api":
    import pages; pages.handle(args[1:])
assert args[0]=="release"
if args[1]=="edit":
    assert "[View the storefront](https://example.github.io/demo/)" in args[args.index("--notes")+1]
    sys.exit()
if args[1]=="list":
    print("[]")
    sys.exit()
assert args[1]=="create" and "--latest=true" in args
assert "paste https://github.com/example/demo" in args[args.index("--notes")+1]
path=pathlib.Path("target/manatan/manatan.json")
assert any(pathlib.Path(arg).name==path.name for arg in args)
data=json.loads(path.read_text())
kind=data["kind"]
assert kind==pathlib.Path.cwd().name.removeprefix("demo-")
entry=next(t for t in json.loads(pathlib.Path("../types.json").read_text())["types"] if t["id"]==kind)
suffix=entry["extension"]
binary=path.parent/entry["releaseFile"]
assert binary.read_bytes()[:4]==b"MNS1" and any(pathlib.Path(arg).name==binary.name for arg in args)
assert data["size"] <= entry["maxMiB"]*1024*1024
archive=path.parent / (data["id"]+"-"+data["version"]+"."+suffix)
assert args[2]==data["id"]+"-v"+data["version"]
assert len(archive.read_bytes())==data["size"] and hashlib.sha256(archive.read_bytes()).hexdigest()==data["sha256"]
if kind=="dictionary":
    assert data["name"]=="Willow" and data["store"]["description"]=="Short definitions"
    assert "license" not in data["store"]
elif kind!="flashcards":
    assert len(data["publisherPublicKey"])==64
    assert json.loads((path.parent/"index.json").read_text())[0]["packageUrl"].endswith("/"+args[2]+"/"+archive.name)
MOCK
chmod +x mock/gh
export PATH="$work/mock:$PATH"
for kind in manga video novel flashcards dictionary; do
  name="demo-$kind"
  if [[ $kind == flashcards ]]; then
    cargo manatan new "$name" --kind "$kind"
  elif [[ $kind == dictionary ]]; then
    cargo manatan new "$name" --kind "$kind" --github example/demo
    if cargo manatan check --project "$name"; then exit 1; fi
    python3 - "$name/dictionary.zip" <<'PY'
import json, sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("index.json", json.dumps(dict(title="Willow", revision="1", format=3, description="Short definitions")))
    z.writestr("term_bank_1.json", json.dumps([["tree", "", "", "", 0, ["a plant"], 1, ""]]))
PY
  else
    cargo manatan new "$name" --kind "$kind" --publisher org.example --github example/demo
  fi
  (
    cd "$name"
    cargo manatan check
    if [[ $kind == flashcards ]]; then
      cargo manatan publish --locked --dry-run --github example/demo
    else
      cargo manatan publish --locked --dry-run
    fi
    test "$(command -v gh)" = "$work/mock/gh"
    cargo manatan publish --locked --github example/demo
    cd target/manatan
    if command -v sha256sum >/dev/null; then sha256sum --check *.sha256; else shasum -a 256 -c *.sha256; fi
    if [[ $kind == flashcards ]]; then
      unzip -t *.manatancards
    elif [[ $kind == dictionary ]]; then
      cmp ./*.zip ../../dictionary.zip
    else
      unzip -t *.manatanext
      test -s index.json
    fi
  )
done

# Exercise draft creation, an interrupted upload and recovery without credentials.
cat > mock/gh <<'MOCK'
#!/usr/bin/env python3
import hashlib, json, pathlib, sys
args = sys.argv[1:]
mock = pathlib.Path(__file__).parent
draft = mock / "draft.json"
if args[0] == "api":
    import pages; pages.handle(args[1:])
assert args[0] == "release"
if args[1] == "edit" and "--notes" in args:
    assert "https://example.github.io/voices/" in args[args.index("--notes")+1]
    sys.exit()
action = args[1]
if action == "list":
    print('[{"tagName":"audio-v0.9.0"}]')
    sys.exit()
if action == "create":
    assert "--draft" in args and not draft.exists()
    state = {"body":args[args.index("--notes")+1], "isDraft":True, "assets":[]}
else:
    state = json.loads(draft.read_text())
    if action == "view":
        print(json.dumps(state))
    elif action == "upload":
        file = pathlib.Path(args[-1])
        assert not any(a["name"] == file.name for a in state["assets"])
        if file.name == "audio.json" and not (mock / "retry").exists():
            sys.exit(1)
        state["assets"].append({"name":file.name,"digest":"sha256:"+hashlib.sha256(file.read_bytes()).hexdigest(),"state":"uploaded"})
    else:
        assert action == "edit" and "--latest=true" in args and "--draft=false" in args
        assert len(state["assets"]) == (3 if args[2] == "audio-v0.9.1" else 5)
        state["isDraft"] = False
draft.write_text(json.dumps(state))
MOCK
chmod +x mock/gh
export PATH="$work/mock:$PATH"
python3 - <<'PY'
import json, os, pathlib
pathlib.Path("sample.webm").write_bytes(bytes.fromhex("1a45dfa3") + os.urandom(2200000))
pathlib.Path("clips.json").write_text(json.dumps([{"expression":"day","source":"Oak","file":"sample.webm"}]))
PY
cargo manatan audio build clips.json voices.manatanaudio
publish=(cargo manatan audio publish voices.manatanaudio --version 1.0.0 --github example/voices --part-mib 1)
"${publish[@]}" --dry-run
test ! -f mock/draft.json
cat target/manatan/audio-v1.0.0/part-*.bin | cmp - voices.manatanaudio
if "${publish[@]}"; then echo 'Expected simulated upload failure' >&2; exit 1; fi
touch mock/retry
"${publish[@]}" --resume | grep -F 'https://github.com/example/voices'
grep -F '"isDraft": false' mock/draft.json >/dev/null

mv mock/draft.json mock/explicit.json
mv mock/retry mock/previous
cargo manatan new voices --kind audio --github example/voices
cp sample.webm voices/recordings/snow.webm
cd voices
cargo manatan check
cargo manatan package
cargo manatan audio validate target/manatan/audio.manatanaudio
cargo manatan publish --dry-run
test ! -f ../mock/draft.json
if cargo manatan publish; then echo 'Expected simulated upload failure' >&2; exit 1; fi
test -s target/manatan/pending-0.9.1.manatanaudio
mv clips.json changed.json
touch ../mock/retry
cargo manatan publish --resume | grep -F 'https://github.com/example/voices'
test ! -f target/manatan/pending-0.9.1.manatanaudio
grep -F '"isDraft": false' ../mock/draft.json >/dev/null

# One catalog spans all SDKs. A failed child upload never advances latest.
mv changed.json clips.json
cd ..
cat > mock/gh <<'MOCK'
#!/usr/bin/env python3
import hashlib,json,pathlib,shutil,sys
root=pathlib.Path(__file__).parent
args=sys.argv[1:]
if args[0]=='api':
    import pages; pages.handle(args[1:])
assert args[0]=='release' and args[2:4]==['--repo','example/library']
action=args[1]
latest=root/'latest'
if action=='list':
    print(json.dumps([dict(tagName=latest.read_text(),isLatest=True)] if latest.exists() else []))
    sys.exit()
tag=args[4]
release=root/tag
state=release/'state.json'
if action=='download':
    assert tag==latest.read_text() or not tag.startswith('store-')
    patterns=[args[i+1] for i,a in enumerate(args) if a=='--pattern']
    for file in {f for p in patterns for f in release.glob(p)}:
        shutil.copy(file,args[args.index('--dir')+1])
elif action=='create':
    release.mkdir()
    if tag.startswith('store-'):
        assert '--latest=true' in args
        shutil.copy(args[-1],release/'store.mns')
        latest.write_text(tag)
    else:
        assert '--draft' in args and '--prerelease' in args
        state.write_text(json.dumps(dict(isDraft=True,body=args[args.index('--notes')+1],assets=[])))
elif action=='view':
    if not state.exists():sys.exit(1)
    print(state.read_text())
else:
    data=json.loads(state.read_text())
    assert data['isDraft']
    if action=='upload':
        file=pathlib.Path(args[5])
        assert file.suffix!='.json' and not (release/file.name).exists()
        if file.name.startswith('part-0002') and not (root/'continue').exists():sys.exit(1)
        shutil.copy(file,release)
        data['assets'].append(dict(name=file.name,digest='sha256:'+hashlib.sha256(file.read_bytes()).hexdigest(),state='uploaded'))
    else:
        assert action=='edit' and '--latest=false' in args and '--draft=false' in args
        data['isDraft']=False
    state.write_text(json.dumps(data))
MOCK
chmod +x mock/gh
cargo manatan store init --github example/library --name "Sky Library"
for path in demo-manga demo-video demo-novel demo-flashcards demo-dictionary voices; do
  cargo manatan store add "./$path"
done
if cargo manatan store add voices; then exit 1; fi
test "$(command -v gh)" = "$work/mock/gh"
catalog=(cargo manatan store publish --part-mib 1)
if "${catalog[@]}"; then echo 'Expected interrupted catalog upload' >&2; exit 1; fi
test ! -f mock/latest
test -s mock/voices-v1.0.0/part-0001-*.bin
touch mock/continue
# An interrupted upload must not create a website either.
test ! -f mock/site-library.json
"${catalog[@]}" --resume | grep -F 'https://example.github.io/library/'
site() { git --git-dir remotes/example/library.git "$@"; }
site show gh-pages:index.html | grep -F 'manatan://add-repo?creation=example%2Flibrary' >/dev/null
test "$(site show gh-pages:index.html | grep -o 'data-kind=' | wc -l | tr -d ' ')" = 6
test "$(site log -1 --format=%ae gh-pages)" = example@users.noreply.github.com
for file in .nojekyll 404.html share.png qr.svg projects/voices/index.html projects/voices/share.png; do
  site cat-file -e "gh-pages:$file"
done
python3 - <<'PY'
import json
state=json.load(open('mock/site-library.json'))
assert state['repo']['homepage']=='https://example.github.io/library/'
assert state['repo']['topics']==['books','manatan-store']
assert state['readme'].count('/projects/')==6
PY
# A custom domain added on GitHub survives the next deployment.
git clone --quiet --branch gh-pages remotes/example/library.git domain
echo books.example > domain/CNAME
git -C domain add CNAME
git -C domain -c user.name=example -c user.email=example@example.invalid commit --quiet -m Domain
git -C domain push --quiet
prior=$(cat mock/latest)
python3 - <<'PY'
import json,pathlib
p=pathlib.Path('demo-flashcards/manifest.json')
p.write_text(json.dumps(dict(json.loads(p.read_text()),version='0.2.0')))
PY
mv voices/clips.json voices/changed.json
"${catalog[@]}" --project demo-flashcards | grep -F '6 projects, 1 changed'
test "$prior" != "$(cat mock/latest)"
test -s mock/demo-flashcards-v0.2.0/store.mns
"${catalog[@]}" --project demo-flashcards | grep -F '6 projects, 0 changed'
site show gh-pages:projects/demo-flashcards/index.html | grep -F '0.2.0' >/dev/null
test "$(site show gh-pages:CNAME)" = books.example

# Publishing again without changes leaves the website and repository alone.
before=$(site rev-parse gh-pages)
writes=$(python3 -c 'import json;print(len(json.load(open("mock/site-library.json"))["writes"]))')
"${catalog[@]}" --project demo-flashcards >/dev/null
test "$before" = "$(site rev-parse gh-pages)"
test "$writes" = "$(python3 -c 'import json;print(len(json.load(open("mock/site-library.json"))["writes"]))')"

# Existing sites, descriptions and READMEs belong to the publisher.
python3 - <<'PY'
import json
p='mock/site-library.json';state=json.load(open(p))
state['repo'].update(homepage='https://books.example/',description='My words')
state['readme']='# My own page'
json.dump(state,open(p,'w'))
c=json.load(open('manatan-store.json'));c['description']='New words';json.dump(c,open('manatan-store.json','w'))
PY
"${catalog[@]}" --project demo-flashcards | grep -F 'Kept your README'
python3 - <<'PY'
import json
p='mock/site-library.json';state=json.load(open(p))
assert state['repo']['homepage']=='https://books.example/' and state['repo']['description']=='My words'
assert state['readme']=='# My own page'
state['pages']['source']={'branch':'main','path':'/docs'}
json.dump(state,open(p,'w'))
PY
before=$(site rev-parse gh-pages)
"${catalog[@]}" --project demo-flashcards 2>&1 | grep -F 'already publishes a different GitHub Pages site'
test "$before" = "$(site rev-parse gh-pages)"

# A license is optional and appears only when the publisher states one.
python3 - <<'PY'
import json,pathlib
p=pathlib.Path('demo-dictionary/manifest.json')
p.write_text(json.dumps(dict(json.loads(p.read_text()),version='1.1.0',license='CC BY-SA 4.0')))
PY
if site show gh-pages:projects/demo-dictionary/index.html | grep -F 'License' >/dev/null; then exit 1; fi
"${catalog[@]}" --project demo-dictionary | grep -F '6 projects, 1 changed'
cmp mock/demo-dictionary-v1.1.0/*.zip demo-dictionary/dictionary.zip

# Preview the same storefront offline, and allow a publisher to opt out.
cargo manatan store preview --no-open
test -s target/manatan/preview/projects/voices/index.html
grep -F 'CC BY-SA 4.0' target/manatan/preview/projects/demo-dictionary/index.html >/dev/null
python3 - <<'PY'
import json
c=json.load(open('manatan-store.json'));c['site']=False;json.dump(c,open('manatan-store.json','w'))
PY
"${catalog[@]}" --project demo-flashcards | grep -F 'Share https://github.com/example/library'
