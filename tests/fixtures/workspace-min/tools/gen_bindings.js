// target host API example (Phase 1a; not shipped yet)
const ctx = polyorch.task;
const ids = polyorch.fs.readFile("idl/schema.idl", { encoding: "utf8" });
polyorch.fs.mkdir("generated", { recursive: true });
polyorch.fs.writeFile("generated/schema.idl", ids);
polyorch.log("generated bindings for", ctx.platform);
