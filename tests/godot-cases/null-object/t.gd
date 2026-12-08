extends Node
const S: Script = preload("res://missing.gd")
const S2: Script = preload("res://exists.gd")
const S3 = preload("res://exists.gd")
var s4: Script
func f() -> void:
	var a := S.foo()
	var b := S2.bar()
	var c := S3.bar()
	var d := s4.foo()
	var e := S.new()
	var g := S2.foo()
	print(a, b, c, d, e, g)
