# Volume

Volume is an optional Peersus extension that shares folders between your paired Linux devices and mounts them as ordinary folders. There is no server: files are read and written directly between the two devices, over the connection Peersus already keeps between them.

## Share a folder

Open **Volume** from the extension page, or enable **Add Volume to navigation** in its settings. Press **Share a folder…** and choose the folder in the application's own dialog. A new share is **Off**: no device sees it until you choose its access.

Each shared folder has its own access: **Off**, **Read** or **Read and write**. Raising it asks you to confirm in a dialog of the application that names the folder. Lowering it takes effect without a question. The **Remember** switch on a share restores it after a restart, at the access it has; turning it on asks you to confirm in the application. **Stop sharing** ends it; **Forget** also removes the remembered decision.

## Who can reach a folder

Two things decide it, and both must allow it:

- **The folder's access**, chosen on the Volume page.
- **The device's permissions**, chosen in Peersus for each paired device: `directories.read` to read your shared folders, and `directories.write` as well to change them.

A device gets the lower of the two. A folder at **Read and write** is read-only for a device without `directories.write`, and is not offered at all to a device without `directories.read`. The extension cannot raise what the application's permissions allow.

## When access is taken away

Taking write access away, on the folder or for a device, refuses new changes at once but lets a file that is being written finish, so a copy in progress is not cut. A file that makes no progress for 30 seconds is closed. The page shows how many files are finishing, and **Stop now** ends them at once. A lost connection still fails the transfer in progress.

## Mount a folder another device shares

Under **Shared by other devices**, press **Mount…** beside a folder and choose an empty folder of yours. The shared folder appears there, read-only or read and write as it is offered to this device. Turn on **Remember** on the running mount and confirm in the application to restore it in the same folder after a restart.

To stop restoring a running mount, turn off its **Remember** switch. If the mount has ended, press **Forget** on its row. If it has no row of its own, press **Forget** under **Remembered mounts**. Unmounting gives your folder back empty. A mount that was not remembered ends with the application or the extension, and its folder is given back empty too.

A mount attached read-only stays read-only while it is attached; when the publisher raises the access, the page says that read and write is available the next time you mount.

## Privacy and limits

Volume shares only the folders you approve, with the paired devices you allow. Read access lets those devices keep copies; write access lets them change or delete files. Choose folders without private keys or other confidential files. Removing the extension removes its remembered shares and mounts, not the files.

Sharing and mounting need Linux with working FUSE access and the adapter packaged with Peersus. On other systems the page says that they are unavailable.

## Build and packaging

The guest and its tests are in `wasm/`. `submission.toml` uses the Peersus source-build and packaging contract to build the WASM archives for Linux, Android, macOS, and Windows, and the optional Linux native-library and process archives. WASM is the store format. The native forms are for trusted local use and are not sandboxes. Sharing and mounting work on Linux only, in every form.
