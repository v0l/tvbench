# Bug fixes

A bug is fixed in the one definition. If the code has a second copy of the thing that broke, the copy is deleted and its callers use the one definition. See [duplicates.md](duplicates.md).

## Steps

1. Name the class in one line, for example "a list that scrolls on hover" or "an on screen keyboard that lays out columns itself". Search the whole repo for every other member: every list, every keyboard, every screen, and every platform path (desktop window, direct launcher, webOS, iOS).
2. Fix every member in the same change, or list each member left with the reason.
3. The red test covers the class through a registry: a list derived from the code (`Destination::ALL`, `PUSHED`, the keyboard owners found by scanning the source, the settings `REGISTRY`) compared with a table of covered members. A new member fails until it is covered. Use `assert_covered`, `assert_present` or `assert_covered_by_tests` from `crates/tv-app/tests/common/registry.rs`. A hand written case for the one place the user showed is not a test of the class.
4. Reproduce through the real input and output path of the device the user reported (Pi direct launcher, webOS, desktop window), not only the headless shortcut.
5. Never relax a shared check or exempt a case to make a change pass. Fix the code the check found.
6. Run `scripts/check-duplicates.sh --changed` before the commit.

## The report

Every bug fix report lists:

- the class
- every member found
- which test covers which member
- what was seen on the real device, and what was not
