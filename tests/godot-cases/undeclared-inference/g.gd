extends Node
var m: Missing
var m2: Missing = 5
var m3: Array[Missing] = []
@export var m4: Missing
signal sig(x: Missing)
func p1(x: Missing, y: Missing = 3) -> void:
	var a := x
	var b := y + 1
	x = 5
	x.foo()
	var c: int = x
	var d := m
	var e := m.size()
	var f: Missing = Node.new()
	var g := f
	var h := m3
	var i := m3[0]
	var j := m2
	for k: Missing in [1, 2]:
		var l := k
		print(l)
	print(a, b, c, d, e, g, h, i, j)
func p2() -> Missing:
	return m
func p3() -> void:
	var r := p2()
	var t := p1(1)
	print(r, t)
