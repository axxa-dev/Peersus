# Chat

Chat is an optional Peersus extension for conversations between paired devices. It has no message server or relay mailbox: in a group, a member that is online may hand a message on between two members that are not paired, and stores nothing of it. History, attachments, and the outbox are stored only on the participating devices.

## Start a conversation

Open **Chat** from the extension page, or enable **Add Chat to navigation** in its settings. Choose a paired device for a direct conversation, or create a group with at least two other devices. Chat sends the same group ID and roster directly to each member, so whoever creates a group must be paired with every member, and Chat must be allowed for each of those paired devices (its permissions, on both devices of each pair). Two members that reach each other only through a third need not allow each other anything. The roster is fixed; create a new group to change it.

Two members that are not paired with each other still reach each other: what one writes is handed to a member that is paired with both, which hands it on. Each member makes a signing key for the group on its own device and tells the creator its public half; the creator, the one device every member reaches itself, passes the public keys on. Everything sent through another member is signed by its writer, so the member in between cannot change it, write in someone else's name or hand it to someone it was not for; it can read it, as any member of the group can. The creator is trusted for the keys it passes on: it could pass on a key of its own for a member and write to the others in that member's name. A member that deleted everything of the group on its device and is offered it again makes a new key, tells the creator, and the creator passes it on in place of the old one. That member keeps nothing: both ends and the member in between must be online at the same time, and what could not be handed on is sent again later by its writer. A member reached only this way can write, attach, react and mark as seen; it cannot ask your device to delete or clear anything, since those permissions are set per paired device.

Your messages appear on the right; received messages appear on the left. Send text, attach a photo, audio file, or other file from the device picker, or react to a message with an emoji. Use **Save file…** to export a received attachment to a location you choose. An exported copy is no longer controlled by Chat.

## Delivery and privacy

- **Not sent · queued:** Chat keeps a copy on this device and retries when the recipient is reachable.
- **Sent:** The recipient's extension confirmed it saved the message. A network connection alone is not confirmation.
- **Seen:** The message was actually visible in the recipient's foreground conversation. An off-screen row or a background app does not send a seen receipt.
- **Delivery unconfirmed:** Chat cannot prove whether the recipient saved the message. In a group, each member has an independent delivery status.

An unsent message can be removed altogether, including from the outbox. Deleting a sent message leaves a **Message deleted** marker. You can delete only your copy, or also ask the recipient to remove theirs. **Clear here…** clears your history; **Clear here and ask others…** also sends requests for the history already shared. **Delete everything here…** removes the conversation and prunes pending deliveries and requests. It cannot recall a copy already saved by another device.

Receiving devices decide independently whether to honor remote message deletion and remote chat clearing. Both settings are off by default. Requests wait locally while a device is offline; if a recipient declines, Chat reports that their copy was kept. Removing the extension removes its local private storage, not other devices' data or files you exported.

## Build and packaging

The guest and its tests are in `wasm/`; **English** and **Română** are supported. `submission.toml` uses the Peersus source-build and packaging contract to build the WASM archives for Linux, Android, macOS, and Windows, and the optional Linux native-library and process archives. WASM is the store format. The native forms are for trusted local use and are not sandboxes.
