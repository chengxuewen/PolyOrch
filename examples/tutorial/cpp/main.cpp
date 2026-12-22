#include <iostream>

extern "C" int add_numbers(int a, int b);

int main() {
    std::cout << "polyglot_cpp: " << add_numbers(2, 3) << "\n";
    return 0;
}
