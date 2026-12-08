extends Node
var _settings: Missing
func get_settings() -> Missing:
	if _settings == null:
		_settings = Missing.new()
	return _settings
func a() -> void:
	var s := get_settings()
	print(s)
