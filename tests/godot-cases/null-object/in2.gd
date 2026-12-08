extends Node
const U = preload("res://gone.gd")
const A = U in true
const B = U in 1.5
const C = U in ^"a"
const D = [U] in [[null]]
const E = (U == null) in [true]
func f() -> void:
	print(A, B, C, D, E)
