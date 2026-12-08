class_name Gen
extends RefCounted
const _W: int = Grid.W
const _C: float = Grid.C
const _WALL: float = 2.5
func f() -> void:
	var a := _W * _C
	var b := _W - 1
	var c := float(_W)
	var d := Vector2(_C, _C)
	var e := Grid.W * 2
	var g := Grid.OK * 2
	var h := _WALL / 2.0
	var i := (_W * _C) / 2.0
	print(a, b, c, d, e, g, h, i)
