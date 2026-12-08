extends Node
var m3: Array[Missing] = []
var m5: Dictionary[String, Missing] = {}
var m6: Missing.Inner
var m7: Node.Missing
func q() -> void:
	var h := m3
	var h2 := m5
	var h3 := m6
	var h4 := m7
	var h5 := m3[0]
	var h6 := m5["a"]
	print(h, h2, h3, h4, h5, h6)
