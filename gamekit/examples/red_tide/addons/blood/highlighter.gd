@tool
extends EditorSyntaxHighlighter
## Colors for .blood files in the script editor.

const WORDS := "as break catch const continue defer dyn else enum errdefer export extern fail fails fn for from if impl in is layer let linear loop match move mut needs namespace priv provide pub region requires return service struct test trait try type where while"
const TYPES := "bool f32 f64 i8 i16 i32 i64 str u8 u16 u32 u64"

var inner := CodeHighlighter.new()


func _get_name() -> String:
	return "Blood"


func _get_supported_languages() -> PackedStringArray:
	return ["blood"]


func _create() -> EditorSyntaxHighlighter:
	return get_script().new()


func _update_cache() -> void:
	var settings := EditorInterface.get_editor_settings()
	var color := func(name: String) -> Color: return settings.get_setting("text_editor/theme/highlighting/" + name)
	inner.number_color = color.call("number_color")
	inner.symbol_color = color.call("symbol_color")
	inner.function_color = color.call("function_color")
	inner.member_variable_color = color.call("member_variable_color")
	inner.clear_keyword_colors()
	for w in WORDS.split(" "):
		inner.add_keyword_color(w, color.call("keyword_color"))
	for w in TYPES.split(" "):
		inner.add_keyword_color(w, color.call("base_type_color"))
	inner.clear_color_regions()
	inner.add_color_region("\"", "\"", color.call("string_color"))
	inner.add_color_region("//", "", color.call("comment_color"), true)
	inner.text_edit = get_text_edit()


func _get_line_syntax_highlighting(line: int) -> Dictionary:
	return inner.get_line_syntax_highlighting(line)
