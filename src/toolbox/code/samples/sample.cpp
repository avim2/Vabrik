#include <vector>
#pragma once
namespace outer::inner { // @@ namespace outer::inner +56
using Ints = std::vector<int>; // @@ type Ints +0
template <typename T, int N = (3 > 2)>
class Box : public Base<T>, private Other { // @@ class Box +22
    Q_OBJECT
public:
    Box() : size_(0), items_{1, 2} {} // @@ constructor Box +0
    explicit Box(int size); // @@ declaration Box +0
    ~Box() { clear(); } // @@ method ~Box +0
    Box(const Box &) = delete; // @@ declaration Box +0
    virtual void draw() const = 0; // @@ declaration draw +0
    int size() const noexcept { return size_; } // @@ method size +0
    bool operator==(const Box &o) const { return size_ == o.size_; } // @@ method operator== +0
    T &operator[](int i) { return items_[i]; } // @@ method operator[] +0
    void operator()(int a) {} // @@ method operator() +0
    explicit operator bool() const { return size_ > 0; } // @@ method operator bool +0
    template <class U> auto map(U f) -> std::vector<U> { // @@ method map +2
        return {};
    }
    struct Inner { int a; }; // @@ struct Inner +0
    enum class Kind : int { A, B }; // @@ enum Kind +0
private:
    int size_ = 0;
    std::vector<T> items_;
    static int count(int n); // @@ declaration count +0
};
template <typename T, int N>
Box<T, N>::Box(int size) // @@ constructor Box::Box +5
    : size_(size),
      items_(size, T{}) {
    if (size > 3) { throw "}"; }
    auto f = [this](int x) { return x + size_; };
}
void Outer::Inner::go(int a) { // @@ method Outer::Inner::go +2
    a++;
}
const char *text = R"x(void fake() { )" )x"; // @@ variable text +0
int limit = 1'000'000; // @@ variable limit +0
constexpr int kMax = 5; // @@ variable kMax +0
std::map<std::string, std::vector<int>> table; // @@ variable table +0
static std::unique_ptr<Box<int, 3>> make(int n) { return nullptr; } // @@ function make +0
auto twice(int n) -> int { return n * 2; } // @@ function twice +0
bool operator<(const Ints &a, const Ints &b) { return false; } // @@ function operator< +0
extern "C" {
int c_function(int a); // @@ declaration c_function +0
void c_body(void) {} // @@ function c_body +0
}
extern "C" int single(void) { return 1; } // @@ function single +0
namespace {
int hidden() { return 1; } // @@ function hidden +0
}
inline namespace v2 { class Late; struct Now {}; } // @@ namespace v2 +0 | struct Now +0
template <> struct Hash<Ints> { int operator()(int) const; }; // @@ struct Hash +0 | declaration operator() +0
struct Final final : Box<int, 3> { using Box::Box; }; // @@ struct Final +0
class [[nodiscard]] Marked {}; // @@ class Marked +0
static_assert(sizeof(int) == 4, "int x() {");
} // namespace outer::inner
TEST(BoxTest, Grows) { // @@ function TEST(BoxTest, Grows) +2
    EXPECT_EQ(1, 1);
}
int main() { return 0; } // @@ function main +0
ACCESS(Add, +)
ACCESS(Sub, -)
namespace after { int one(); } // @@ namespace after +0 | declaration one +0
API_FUNC(int) exported(void); // @@ declaration exported +0
API_FUNC(int)
exported_too(int a) { return a; } // @@^1 function exported_too +1
OLD(3.12) static inline Py_ssize_t // @@ function old_name +2
old_name(int f) {
}
OLD(3.12) API_DATA(const char *) coding; // @@ variable coding +0
NO_EXPORT STEALS(1) Object * ensure(int a) NOEXCEPT; // @@ declaration ensure +0
void broken(int a) { // @@ function broken +3
  if (a) {
void after_broken() {} // @@ function after_broken +0
int last() { return 1; } // @@ function last +0
