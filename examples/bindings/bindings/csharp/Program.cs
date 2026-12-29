using System;
using PolyglotBindings;

internal static class Program
{
    private static int Main()
    {
        const uint expectedDefault = 2966450979u;
        const uint expectedEmpty = 2166136261u;
        const uint expectedUtf8 = 2821410989u;

        uint abi = PolyglotCore.GetAbiVersion();
        uint score = PolyglotCore.Score("polyglot", 150);
        uint empty = PolyglotCore.Score("", -5);
        uint nullLabel = PolyglotCore.Score(null, -5);
        uint utf8 = PolyglotCore.Score("café", 150);
        if (abi != 1 || score != expectedDefault || empty != expectedEmpty
            || nullLabel != expectedEmpty || utf8 != expectedUtf8)
        {
            Console.Error.WriteLine("csharp_binding: assertion failed");
            return 1;
        }
        Console.WriteLine($"polyglot_core: abi={abi} score={score}");
        return 0;
    }
}
