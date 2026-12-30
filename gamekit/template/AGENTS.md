# {{title}}

This is a Godot 4 game whose code is written in Blood (`.blood` files). Write new code in Blood too, not in GDScript or C#, unless the
user asks for that. Blood is a young language and you probably know little of it. Do not guess from Rust or Swift; look it up.

- **The tool** is `bgd`, and `godot` is the Godot that belongs to it. Vabrik's game kit brings both, and a chat in Vabrik finds them by
  these names. Elsewhere: the second line of `blood_gen/bgd_path.txt` names `HOME/tool/bgd`, and the program is `HOME/bgd.cmd`. If neither
  is there, this PC has no game kit: tell your user to get it in Vabrik.
- **Read `HOME/docs/guide.md` whole before you write Blood.** `HOME/docs/csharp.md` puts C# and Blood side by side, and
  `HOME/examples` has complete games.
- `bgd doc Node2D` or `bgd doc Node.add_child` shows how anything of Godot looks in Blood.

Work in this circle, from the folder of this file:

1. Write. A class is a `pub struct` whose first field is `base: SomeGodotClass`; all other fields need default values.
2. `bgd check` finds mistakes in seconds, without the engine.
3. `bgd test` runs the `test` blocks in the Blood code.
4. `bgd run . -- --headless --quit-after 60` builds and plays without a window. Read the output: it must have no `ERROR`.
5. `bgd run` shows the game to the user; `bgd edit` opens the Godot editor.

`blood_gen/` and the libraries in `bin/` are generated. Never edit them, and keep them out of git.
