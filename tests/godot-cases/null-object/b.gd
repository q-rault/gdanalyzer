extends Node
const S: Script = preload("res://gone.gd")
const U = preload("res://gone.gd")
func f() -> void:
	var a := S.foo()
	var b := S.new()
	var c := U.foo()
	var d = U.foo()
	print(a, b, c, d)
