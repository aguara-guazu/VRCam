# Release tools

What turns the repository into what a buyer downloads. Like the rest of `tools`, they are not part of the package.

| File | What it is for |
| --- | --- |
| `release.py` | Puts together the folder and the zip that are delivered |
| `make_unitypackage.py` | Builds the Unity package without opening Unity. `release.py` uses it |
| `zip-readme.txt` | The `README.txt` of the zip: what each file is and the steps, in the three languages |
| `extras/` | Optional. Whatever is in it goes into the zip as it is: the terms of use, for example |
| `check-package.sh` | Imports the Unity package into a project that never had VRCam and checks it there |
| `VRCamReleaseCheck.cs` | The check itself. The script copies it to the clean project |

## Making a release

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
    README.txt
    SHA256SUMS.txt
dist/VRCam-<version>.zip                  that folder, zipped: what is uploaded to the store
dist/VRCam-<version>.manifest.tsv         what the Unity package carries, for the check
```

- **The version** is the one in `companion/Cargo.toml`: one number for the whole product, the camera and the app. Raise it there before a release, also when only the camera changed.
- `--publisher` goes into the installer's data (see [`companion/README.md`](../../companion/README.md)). Without it those fields are left empty, and the script says so.
- `--skip-app-build` uses the executable already in `companion/target/release`.
- The guides are `Assets/VRCam/README*.md` turned into one HTML file each, with nothing outside the file. That needs the `markdown` package of Python (`pip install markdown`). A link to a file the buyer does not get stops the script.
- The script ends with notes about what is still open: changes that are not committed, no publisher, no signature, no terms of use.

## What the Unity package carries

`Assets/VRCam` as git tracks it, with the identifiers (`.meta`) of the project, except:

- **The generator** (`Editor/*.cs` and its assembly). The buyer gets the prefab already generated. Without the generator there is no *Rebuild prefab* menu to press by mistake, and no code of ours compiled against the API of VRCFury in the buyer's project. What stays is `Editor/Installer`, the `Tools → VRCam → Install…` window, which depends on nothing.
- **The source model** (`Models/*.fbx`). The prefab uses the mesh baked from it, in `Generated/Meshes`. The textures of the model do go in: the material of the body uses them.

Before writing the file, `make_unitypackage.py` checks that the result is whole: every file has its `.meta`, none is a Git LFS pointer, every reference points to another file of the package, to the VRChat SDK, to VRCFury or to something built into Unity, every file is used by the prefab or listed as an extra, and every `#include "VRCam…"` of a shader finds its file. A file added to `Assets/VRCam` that the prefab does not use stops it until the file is listed in `EXTRAS` or in `EXCLUDED`, at the top of the script.

The same input gives the same bytes: the dates inside the package are those of the last commit.

## Checking the package

`check-package.sh` does what a buyer does. It makes a project with the packages and the settings of this one (the VRChat SDK and VRCFury) and an empty `Assets` folder, imports the package there with Unity in batch mode, and runs `VRCamReleaseCheck.Check`:

- every entry of the package is in place with its identifier, Unity imported every file, and nothing else is in the folder;
- the installer compiled, the generator is not there, and the only menu of VRCam is the installation window;
- no component of the prefab lost its script and no reference is missing, in the prefab or in any other file;
- every pass of the two shaders compiles in the stereo modes VRChat builds;
- for each of the three menu languages: the installer puts the camera on a test avatar, the phone and the pens end up at the hands, the avatar is processed as on an upload, its menu has one VRCam entry, the synced bits are the ones the guide says, and neither the other two menus nor the samples of the editor reach the uploaded avatar.

The lines that start with `VRCAM-RELEASE:` are the result; a line with `WRONG` is a failure. The first run creates the project and imports its packages, which takes several minutes; the following ones take much less. The logs are left in the project (`Import.log`, `Check.log`), by default in the temp folder.

What it does not cover: the installation window itself (the check calls the same routine, but does not open the window), a project with other versions of the SDK or of VRCFury, and anything that happens inside VRChat.

## Still open before selling

- **Terms of use.** The license is not defined. When there is a text, it goes in `extras/` with a name that starts with `TERMS` or `LICENSE`.
- **Who publishes the app**, and whether the installer and the app are signed (see "Installing" in [`companion/README.md`](../../companion/README.md)).
- **The Japanese texts** were not reviewed by a native speaker: the menu, the app, the installer, the guide and `zip-readme.txt`.
- The guides have no images.
