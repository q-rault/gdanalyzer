extends Node
const U = preload("res://missing2.gd")
const A1 = U or false
const A2 = U != null
const A3 = U == 1
const A4 = U in [1]
const A5 = U == U
const A6 = -U
const A7 = U < null
func f() -> void:
	var a: bool = A1
	var b: bool = A2
	var c: int = A2
	print(a, b, c, A3, A4, A5, A6, A7)
