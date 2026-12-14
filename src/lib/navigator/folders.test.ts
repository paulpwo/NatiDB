import { describe, expect, it } from "vitest";
import { conn } from "../connections/fixtures";
import { normalizeFolders } from "../settings/schema";
import { folderNameError, folderNames } from "./folders";

describe("folderNameError", () => {
  it("rejects empty and blank names", () => {
    expect(folderNameError("", [])).toBe("Enter a folder name.");
    expect(folderNameError("   ", [])).toBe("Enter a folder name.");
  });

  it("rejects the name of another folder, ignoring case and spaces", () => {
    expect(folderNameError(" work ", ["Work", "Home"])).toBe('A folder named "Work" already exists.');
  });

  it("accepts a new name, and the current name of the folder being renamed (even recased)", () => {
    expect(folderNameError("Staging", ["Work"])).toBeNull();
    expect(folderNameError("work", ["Work", "Home"], "Work")).toBeNull();
    expect(folderNameError("Home", ["Work", "Home"], "Work")).toBe('A folder named "Home" already exists.');
  });
});

describe("folderNames", () => {
  it("merges connection folders with stored folders, sorted and without duplicates", () => {
    const connections = [conn({ id: "a", folder: "Work" }), conn({ id: "b", folder: null })];
    expect(folderNames(connections, [{ name: "Archive", color: null }, { name: "Work", color: "#e5484d" }])).toEqual(["Archive", "Work"]);
  });
});

describe("normalizeFolders", () => {
  it("keeps valid entries, trims names, lowercases colors and drops junk and case-insensitive duplicates", () => {
    expect(
      normalizeFolders([
        { name: " Work ", color: "#E5484D" },
        { name: "work", color: "#30a46c" },
        { name: "Home", color: "red" },
        { name: "", color: null },
        { color: "#30a46c" },
        "Other",
        null,
      ]),
    ).toEqual([
      { name: "Work", color: "#e5484d" },
      { name: "Home", color: null },
    ]);
    expect(normalizeFolders("nope")).toEqual([]);
  });
});
