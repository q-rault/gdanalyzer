extends Node
var n: Node
var o: Object
var r: Resource
func f() -> void:
	var a := n.foo()
	var b := o.foo()
	var c := r.foo()
	print(a, b, c)
