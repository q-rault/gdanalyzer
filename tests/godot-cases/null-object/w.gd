extends Node
const U = preload("res://missing2.gd")
const V: Resource = preload("res://missing3.tres")
func f() -> void:
	var a := U.foo()
	var b = U.foo()
	var c := V.foo()
	var d: int = U
	var e := U
	print(a, b, c, d, e)
