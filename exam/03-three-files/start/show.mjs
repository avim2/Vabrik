// One line for a note, as the list shows it
export function line(note) {
  return note.text + (note.tag ? " #" + note.tag : "");
}
