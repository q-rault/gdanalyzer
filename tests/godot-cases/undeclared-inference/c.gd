extends Node
func f() -> void:
	var d1 := Missing in [1]
	var d2 := 1 in Missing
	var d3 := Missing is int
	var d4 := Missing as int
	var d5 := 1 if Missing else 2
	var d6 := Missing if true else 2
	var d7 := Missing or false
	var d8 := [Missing]
	var d9 := Missing.X.Y
	var e1 := (Missing)
	var e2 := Missing.new()
	var e3 := float(Missing)
	print(d1, d2, d3, d4, d5, d6, d7, d8, d9, e1, e2, e3)
