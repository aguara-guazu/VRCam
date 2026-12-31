# Release tools

How a version gets to whoever uses Nitro Cam. Like the rest of `tools`, they are not part of the package.

## Publishing a version

The three parts are published on their own. A tag starts the workflow, which builds, tests and publishes the release with its files:

| Part | Where its version is | Tag | What the release carries |
| --- | --- | --- | --- |
| Companion | `version` in `companion/Cargo.toml` (and `Cargo.lock`: `cargo check` updates it) | `companion-v1.2.3` | `VRCamCompanion-Setup-1.2.3.exe` |
| Android | `versionName` in `android/app/build.gradle.kts` | `android-v1.2.3` | `VRCam-1.2.3.apk` |
| Camera | `Version` in `Assets/VRCam/Editor/Installer/VRCamUpdates.cs` | `prop-v1.2.3` | `VRCam-1.2.3.unitypackage` and the guides |

    git tag android-v0.2.0 && git push origin android-v0.2.0

- A tag that is not the one of the version in the files stops the workflow (`check-tag.sh`).
- The notes are the commits that touched that part since its version before (`publish.sh`). They can be edited on GitHub afterwards.
- *Run workflow*, in the Actions tab, does everything except publishing.
- Those three releases are where the apps look for their updates. People download from the one with everything, below.
- The names of the tags and of the files are what the apps look for: changing them leaves the versions that are already installed without updates. That is why these files still have [the old name](../../docs/development.md#the-old-name).
- Before a version of the camera, run `python tools/release/release.py --prop` and `tools/release/check-package.sh` with the package and the manifest it leaves in `dist/`: the workflow does not open Unity.

### The release with everything

The README links to the *latest* release, which carries the three files with names that never change: `NitroCam.unitypackage`, `NitroCamCompanion-Setup.exe` and `NitroCam.apk`. Once the parts that changed are published:

1. Add a section `## 1.2.3` to [`CHANGELOG.md`](../../CHANGELOG.md), written for whoever uses Nitro Cam, and commit it.
2. `git tag v1.2.3 && git push origin v1.2.3`

The workflow (`publish-all.sh`) takes the files of the version each part has in that commit, checks them and publishes them together. It builds nothing: a part that is not published yet stops it. **After publishing one part, publish this one too**, or the links of the README keep giving the version before. `GITHUB_REF_NAME=v1.2.3 DRY_RUN=1 bash tools/release/publish-all.sh` leaves everything in `out/` without publishing.

### Who can publish

Two rulesets of the repository (*Settings → Rules*) let only its owner write to `main` and create, move or delete tags. The workflows only publish from a tag.

The apps look for the versions without identifying themselves, so this only works while the repository is public: in a private one GitHub answers 404 and they find nothing.

### The key of the app for Android

Android only accepts an update signed with the same key. **If it is lost, whoever has the app has to uninstall it to get a new version.** It is in the secrets of the repository, `ANDROID_KEYSTORE_BASE64` and `ANDROID_KEYSTORE_PASSWORD`, which cannot be read back from GitHub: keep a copy somewhere else. The workflow checks the result against the certificate written in it.

## Everything in one zip

What follows is another way of delivering it, for a store: the camera and the app together.

| File | What it is for |
| --- | --- |
| `release.py` | Puts together the folder and the zip that are delivered |
| `check-tag.sh`, `publish.sh`, `publish-all.sh`, `fetch_packages.py` | What the workflows of `.github/workflows` use |
| `make_unitypackage.py` | Builds the Unity package without opening Unity. `release.py` uses it |
| `zip-readme.txt` | The `README.txt` of the zip: what each file is and the steps, in the three languages |
| `licenses.py` | Writes the texts of the licenses that travel with the companion and with the app for Android. To be run when `LICENSE-NONCOMMERCIAL.md` or the packages of the companion change; with `--check` it only says whether they are up to date |
| `extras/` | Optional. Whatever is in it goes into the zip as it is |
| `check-package.sh` | Imports the Unity package into a project that never had Nitro Cam and checks it there |
| `VRCamReleaseCheck.cs` | The check itself. The script copies it to the clean project |

### Making the zip

From Git Bash, at the root of the repository:

```
python tools/release/release.py --publisher "WHO PUBLISHES THE APP"
tools/release/check-package.sh
```

The first command leaves in `dist/`, which git ignores:

```
dist/VRCam-<version>/
    VRCam-<version>.unitypackage          the camera, for Unity
    VRCamCompanion-Setup-<version>.exe    the installer of the app
    Guide.en.html  Guide.es.html  Guide.ja.html
    LICENSE-Companion.txt  LICENSE-Camera.md
    README.txt
    SHA256SUMS.txt
dist/VRCam-<version>.zip                  that folder, zipped: what is uploaded to the store
dist/VRCam-<version>.manifest.tsv         what the Unity package carries, for the check
```

- **The version** is the one in `companion/Cargo.toml`: the one of the app names the zip, whatever the version of the camera is.
- `--publisher` goes into the installer's data (see [`companion/README.md`](../../companion/README.md)). Without it those fields are left empty, and the script says so.
- `--skip-app-build` uses the executable already in `companion/target/release`.
- The guides are `Assets/VRCam/README*.md` turned into one HTML file each, with nothing outside the file. That needs the `markdown` package of Python (`pip install markdown`). A link to a file the buyer does not get stops the script.
- The script ends with notes about what is still open: changes that are not committed, no publisher, no signature, no terms of use.

## What the Unity package carries

`Assets/VRCam` as git tracks it, with the identifiers (`.meta`) of the project, except:

- **The generator** (`Editor/*.cs` and its assembly). The buyer gets the prefab already generated. Without the generator there is no *Rebuild prefab* menu to press by mistake, and no code of ours compiled against the API of VRCFury in the buyer's project. What stays is `Editor/Installer`, the `Tools → Nitro Cam → Install…` window, which depends on nothing.
- **The source model** (`Models/*.fbx`). The prefab uses the mesh baked from it, in `Generated/Meshes`. The textures of the model do go in: the material of the body uses them.

Before writing the file, `make_unitypackage.py` checks that the result is whole: every file has its `.meta`, none is a Git LFS pointer, every reference points to another file of the package, to the VRChat SDK, to VRCFury or to something built into Unity, every file is used by the prefab or listed as an extra, and every `#include "VRCam…"` of a shader finds its file. A file added to `Assets/VRCam` that the prefab does not use stops it until the file is listed in `EXTRAS` or in `EXCLUDED`, at the top of the script.

The same input gives the same bytes: the dates inside the package are those of the last commit.

## Checking the package

`check-package.sh` does what a buyer does. It makes a project with the packages and the settings of this one (the VRChat SDK and VRCFury) and an empty `Assets` folder, imports the package there with Unity in batch mode, and runs `VRCamReleaseCheck.Check`:

- every entry of the package is in place with its identifier, Unity imported every file, and nothing else is in the folder;
- the installer compiled, the generator is not there, and the only menu of Nitro Cam is the installation window;
- no component of the prefab lost its script and no reference is missing, in the prefab or in any other file;
- every pass of the two shaders compiles in the stereo modes VRChat builds;
- for each of the three menu languages: the installer puts the camera on a test avatar, the phone and the pens end up at the hands, the avatar is processed as on an upload, its menu has one Nitro Cam entry, the synced bits are the ones the guide says, and neither the other two menus nor the samples of the editor reach the uploaded avatar.

The lines that start with `VRCAM-RELEASE:` are the result; a line with `WRONG` is a failure. The first run creates the project and imports its packages, which takes several minutes; the following ones take much less. The logs are left in the project (`Import.log`, `Check.log`), by default in the temp folder.

What it does not cover: the installation window itself (the check calls the same routine, but does not open the window), a project with other versions of the SDK or of VRCFury, and anything that happens inside VRChat.

## Still open before selling

- **Who publishes the app**, and whether the installer and the app are signed (see "Installing" in [`companion/README.md`](../../companion/README.md)).
- **The Japanese texts** were not reviewed by a native speaker: the menu, the app, the installer, the guide and `zip-readme.txt`.
- The guides have no images.
