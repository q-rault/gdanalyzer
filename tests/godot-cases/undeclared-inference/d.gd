extends Node
func g1() -> Missing:
	pass
func g2() -> Missing:
	return
func g3(x: int) -> Missing:
	if x > 0:
		return 1
func g4() -> Missing:
	return g1()
func g5() -> Missing.Inner:
	return 2
static func g6() -> Missing:
	return null
func g7() -> Missing:
	var v := g1() as Node
	var w := g1() is Node
	g1().foo()
	var n: int = g1()
	return [v, w, n]
func h() -> void:
	var a := g5()
	var b := g6()
	var c = g1()
	var d := g4() + 1
	print(a, b, c, d)
