var a = [1, [2, [3, [4]]]]; function f(n) { return n <= 0 ? 0 : f(n - 1) + 1; } f(4) + a.length;
