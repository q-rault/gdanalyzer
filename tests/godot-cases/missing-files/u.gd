extends Node
const SF: Script = preload("res://nope.gd")
const W: int = Missing.W
func f() -> void:
	var a := Gone.color()
	var b := Gone.tick
	var c = Gone.tick
	var d := There.color()
	var e := SF.a_to_v3(1)
	var f2 := SF.new()
	var cx := W / 2.0
	var dx := 1.0 - cx
	var cy := W * 2
	var dy := cy
	var g := Gone
	print(a, b, c, d, e, f2, cx, dx, cy, dy, g)
