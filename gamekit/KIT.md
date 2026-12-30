# The game kit for Godot

This folder is what Vabrik's optional game kit adds to its downloads of Godot, Blood and Clang. `installer/gamekit.py` packs it; `updates/gamekit.py`
fetches and unpacks it on the PC of whoever asks for it. It is not in Vabrik's setup file.

It is "Blood for Godot 4", version 0.1.0 (MIT, see LICENSE; Godot's API description: THIRD-PARTY.md), without its tests, its film and its own setup.
Changed for Vabrik:

- `bgd` starts with the Python that Vabrik brings, `godot` starts the Godot of the kit, and Clang is looked for in the kit first.
- A new project tells Godot of its library before Godot looks for it. Without that, Godot 4.8 crashed on closing after its first look at a project.
- What Blood keeps from earlier builds is thrown away once it takes more than 2 GB.
- Messages and the notes for agents name Vabrik instead of the kit's own setup.
