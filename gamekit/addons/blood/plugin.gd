@tool
extends EditorPlugin
## Builds the project's Blood code: when the game starts, and with the button in the Blood panel.

const PATHS := "res://blood_gen/bgd_path.txt"
const TEXT_FILES := "docks/filesystem/textfile_extensions"

var panel: VBoxContainer
var button: Button
var output: RichTextLabel
var highlighter: EditorSyntaxHighlighter
var worker: Thread


func _enter_tree() -> void:
	panel = VBoxContainer.new()
	panel.name = "Blood"
	panel.custom_minimum_size.y = 160
	button = Button.new()
	button.text = "Build Blood code"
	button.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	button.pressed.connect(build)
	panel.add_child(button)
	output = RichTextLabel.new()
	output.size_flags_vertical = Control.SIZE_EXPAND_FILL
	output.selection_enabled = true
	output.focus_mode = Control.FOCUS_CLICK
	output.scroll_following = true
	output.add_theme_font_override("normal_font", get_theme_font("source"))
	output.meta_clicked.connect(_open)
	panel.add_child(output)
	add_control_to_bottom_panel(panel, "Blood")
	add_tool_menu_item("Build Blood code", build)
	# Show .blood files in the FileSystem dock, and open them as text.
	var settings := EditorInterface.get_editor_settings()
	var kinds: String = settings.get_setting(TEXT_FILES)
	if not "blood" in kinds.split(","):
		settings.set_setting(TEXT_FILES, kinds + ",blood")
	highlighter = preload("highlighter.gd").new()
	EditorInterface.get_script_editor().register_syntax_highlighter(highlighter)


func _exit_tree() -> void:
	if worker:
		worker.wait_to_finish()
	EditorInterface.get_script_editor().unregister_syntax_highlighter(highlighter)
	remove_tool_menu_item("Build Blood code")
	remove_control_from_bottom_panel(panel)
	panel.queue_free()


func get_theme_font(font: String) -> Font:
	return EditorInterface.get_editor_theme().get_font(font, "EditorFonts")


## Called by the editor before it starts the game. False stops the start.
func _build() -> bool:
	if worker:
		worker.wait_to_finish()
		worker = null
	return _finish(_run())


func build() -> void:
	if worker:
		return
	EditorInterface.save_all_scenes()
	button.disabled = true
	output.text = "Building..."
	make_bottom_panel_item_visible(panel)
	worker = Thread.new()
	worker.start(func() -> void: _built.call_deferred(_run()))


func _built(result: Array) -> void:
	if worker:
		worker.wait_to_finish()
		worker = null
	button.disabled = false
	_finish(result)


## [program, arguments before the command], or [] if the tool is not known.
func _tool() -> Array:
	var file := FileAccess.open(PATHS, FileAccess.READ)
	if file:
		var lines := file.get_as_text().split("\n")
		if lines.size() > 1 and FileAccess.file_exists(lines[0]) and DirAccess.dir_exists_absolute(lines[1]):
			return [lines[0], [lines[1]]]
	var home := OS.get_environment("BGD_HOME")
	if home:
		return ["python" if OS.has_feature("windows") else "python3", [home.path_join("tool/bgd")]]
	return []


## [exit code, text]
func _run() -> Array:
	var program := _tool()
	if not program:
		return [1, "The `bgd` tool is not known yet. Run `bgd build` once in this project's folder, or set BGD_HOME to the folder of the bindings."]
	var out := []
	var code := OS.execute(program[0], program[1] + ["build", ProjectSettings.globalize_path("res://").trim_suffix("/")], out, true)
	if code == -1:
		return [1, "%s does not start." % program[0]]
	return [code, "".join(out).strip_edges()]


func _finish(result: Array) -> bool:
	_show(result[1])
	if result[0] != 0:
		make_bottom_panel_item_visible(panel)
		push_error("The Blood code was not built; see the Blood panel.")
		return false
	for path in GDExtensionManager.get_loaded_extensions():
		if path.begins_with("res://bin/") and _uses_blood(path):
			GDExtensionManager.reload_extension.call_deferred(path)
	for file in DirAccess.get_files_at("res://bin"):
		var path := "res://bin/" + file
		if file.ends_with(".gdextension") and not GDExtensionManager.is_extension_loaded(path) and _uses_blood(path):
			GDExtensionManager.load_extension.call_deferred(path)
	return true


func _uses_blood(path: String) -> bool:
	var file := ConfigFile.new()
	return file.load(path) == OK and file.get_value("configuration", "entry_symbol", "") == "bgd_entry"


## Shows the text, with links where it names a place in a file.
func _show(text: String) -> void:
	output.clear()
	var place := RegEx.create_from_string("([\\w./\\\\-]+\\.blood):(\\d+)")
	for line in text.split("\n"):
		var at := 0
		for found in place.search_all(line):
			output.add_text(line.substr(at, found.get_start() - at))
			output.push_meta(found.get_string())
			output.add_text(found.get_string())
			output.pop()
			at = found.get_end()
		output.add_text(line.substr(at) + "\n")


func _open(place: String) -> void:
	var at := place.rfind(":")
	var path := "res://" + place.left(at).replace("\\", "/")
	if ResourceLoader.exists(path):
		EditorInterface.edit_resource(load(path))
	else:
		OS.shell_open(ProjectSettings.globalize_path(path))
