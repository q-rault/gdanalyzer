extends Node
const U = preload("res://gone.gd")
const A = U in {1: 2}
const B = U in {null: 2}
const C = U in "abc"
const D = U in [null]
const E = U in PackedInt32Array([1])
const F = U in null
const G = U in U
const H = U in 1
const J = 1 in U
const K = null in U
const L = "a" in U
const M = U in [U]
const N = U in Vector2(1, 2)
const O = U in PackedStringArray(["a"])
const P = U in &"abc"
const R = U in []
const S = [1] in U
func f() -> void:
	var b: bool = D
	var c: int = D
	print(A, B, C, D, E, F, G, H, J, K, L, M, N, O, P, R, S, b, c)
