extends Node


func f(a: int, s: String, n: Node, v: Vector2, any: Variant, arr: Array[int]) -> void:
	if a == "1":
		print(1)
	if s != 3:
		print(2)
	if v == 1.0:
		print(3)
	# Valid: null, numbers, Variant, the same type, StringName.
	if n == null or a == 1.0 or a == any or s == &"x" or v != Vector2.ZERO:
		print(4)
	if arr == [] or arr != null or n == self:
		print(5)
	if "x" in arr:
		print(6)
