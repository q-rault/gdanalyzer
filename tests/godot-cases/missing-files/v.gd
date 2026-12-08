extends Node
const W: int = Missing.W
const K: int = W * 2
const K2 = W * 2
var mv := W * 3
func f() -> void:
	var cx := W / 2.0
	var dx := 1.0 - cx
	var cy := W * 2
	var dy := cy
	var e := (W * 2) / 2.0
	var g := float(W * 2)
	var h: float = W * 2
	var i = W * 2
	var j := i + 1
	var k := K + 1
	var l := K2
	var m: Array = [W * 2]
	print(cx, dx, cy, dy, e, g, h, i, j, k, l, m)
