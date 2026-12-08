extends Node
func f() -> void:
	var a1 := Missing.X
	var a2 := 2.0 * Missing
	var a3 := Missing == 1
	var a4 := Missing and true
	var a5 := -Missing
	var a6 := str(Missing)
	var a7 := Missing.foo()
	var a8 := Missing[0]
	var a9 := not Missing
	var b1 := a1
	var b2 := a1 == 2
	var b3 := a1 + 1
	var b4 := a1.x
	var b5 := -a1
	var b6 := a1 < 2
	var b7 := [a1]
	var b8 := a1 as int
	var b9 := a1 is int
	var c1 := 1 if a1 else 2
	var c2 := a1 if true else 2
	var c3 := a1 % 2
	var c4 := "%s" % a1
	var c5 := a1 in [1]
	print(a1, a2, a3, a4, a5, a6, a7, a8, a9, b1, b2, b3, b4, b5, b6, b7, b8, b9, c1, c2, c3, c4, c5)
