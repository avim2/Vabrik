"""def fake(): pass"""
import os
LIMIT = 10  # @@ variable LIMIT +0
A, B = 1, 2  # @@ variable A +0 | variable B +0
name: str = "x"  # @@ variable name +0
table = {  # @@ variable table +2
    "def fake():": 1,
}
table["x"] = 3
type Pair[T] = tuple[T, T]  # @@ type Pair +0
def outer(a: dict[str, int] = {}, *args, **kw) -> "x":  # @@ def outer +8
    """def inside_text():
    pass
"""
    def inner(): return 1  # @@ def inner +0
    x = 5
    # def commented():

    return inner
async def fetch(url): pass  # @@ def fetch +0
@decorator(lambda x: x)
class Thing(Base, metaclass=Meta):  # @@ class Thing +13
    field = 3
    def method(self,  # @@ def method +4
               a=(1, 2),
               b="):"):
        if a: return f"{a!r:>{b}} {'}'} }}"
        return a
    @property
    def size(self): return 1  # @@ def size +0
    class Deep:  # @@ class Deep +4
        async def run(self):  # @@ def run +3
            pass
# a comment at the start of the line does not end the class
            return 1
if os.name == "nt":
    def windows(): pass  # @@ def windows +0
match = 5; text = "a\
b"  # @@^1 variable match +0 | variable text +1
