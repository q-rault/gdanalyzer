extends Node
const W: int = Missing.W
const C: float = Missing.C
var x: float = W * C
var y = W - 1
var z = W * y
func f() -> void:
	var r := Rect2i(0, 0, W, W)
	var v := Vector2(C, C)
	var g := float(W)
	var c := Color(Color.RED)
	print(r, v, g, c)
