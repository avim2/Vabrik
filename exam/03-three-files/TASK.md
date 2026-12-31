kind: code
title: a change over three files

In this small program a note has one tag. It is to have as many as people like.

- `add(notes, text, tags)` takes a list of tags; without it the note has none. The same tag twice counts once, whatever its capitals: the
  first way of writing it stays.
- A note holds them as `tags`, in the order in which they were given. `tag` is gone from the notes and from the file.
- `withTag(notes, tag)` finds a note by any of its tags, whatever the capitals.
- `line(note)` shows them all behind the text, each with a `#`: `Buy reeds #garden #pond`. A note without tags is only its text.
- Files are saved as version 2. Files of version 1 are still read, and nothing in them is lost; people have thousands of them. A file of a
  later version is refused with an error that names its version, and is not touched.

Bring the tests along. Run them with `node --test`.
