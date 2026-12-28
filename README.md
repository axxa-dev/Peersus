# Peersus themes

This branch holds the themes the Peersus application offers to everybody. A theme is a set of colours and nothing else.
Nothing here is code and nothing here is run: the application downloads the list only when a person presses *Show themes*,
and keeps a theme only when they save it.

```
themes/<name>.json    one theme, as the application's editor exports it
themes/themes.json    the list the application downloads: every theme above, in one file
```

## Making a theme

1. **Make it.** In the application: Settings → Themes → *CUSTOM THEME*. Choose an element and type its colour; the whole
   window follows while you type.
2. **Name it and save it**, then use it for a while, on a phone too if you have one.
3. **Export it.** Settings → Themes → *IMPORT / EXPORT* → *Export theme file…* On a phone, *Export / copy theme JSON* gives the
   text: save it as a file whose name ends in `.json`.
4. **Share it.** Settings → Themes → *Share a theme (opens browser)* opens the upload page of `themes/` here. Upload the
   file, choose *Create a new branch for this commit and start a pull request*, and say in a sentence what the theme is for.

A maintainer looks at every theme before it is offered.

## What is accepted

- The file is the one the application exports, at most 64 KiB, with a name of 1–64 characters no other theme here has.
- It can be read. These pairs need a contrast of at least 4.5 to 1: primary text on the page background, on cards and
  panels, and on raised controls; portal text on the portal disc; primary button text on its button; warning text on its
  background. The theme has to give both colours of each pair.
- The name is not somebody else's: no brand, no person, nothing that offends.

Do not edit `themes.json` by hand. It is made out of the files (`cargo xtask themes-offer`), and the check on every pull
request (`cargo xtask check-themes`) fails when a theme cannot be offered or the list is not the list of its files.

## Licence

Themes are contributed under the licence of the project (Apache-2.0). By opening a pull request you agree that your theme
is shared under it.
