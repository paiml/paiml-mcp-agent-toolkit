//! Planted dead code, and code that only looks dead, in Lua.

use super::c_tests::{names, write};
use super::lua_project::analyze;

/// The dead and the uncertain names.
fn check(files: &[(&str, &str)], dead: &[&str], uncertain: &[&str]) {
    let report = analyze(write(files).path());
    assert_eq!(names(&report.dead), dead, "{:#?}", report.dead);
    assert_eq!(
        names(&report.uncertain),
        uncertain,
        "{:#?}",
        report.uncertain
    );
}

const TOOLS: &str = "local M = {}\n\
    local function helper() return 1 end\n\
    local planted_value = function() return 2 end\n\
    local later\n\
    function later() return 3 end\n\
    -- M.planted() is only named here\n\
    function M.used() return helper() + later() end\n\
    function M.planted() return planted_too() end\n\
    M.called = function() end\n\
    M.__index = M\n\
    function M:planted_method() end\n\
    function M:method() end\n\
    return M\n";

const MAIN: &str = "local tools = require('lib.tools')\n\
    local function planted_local() end\n\
    function love.draw() tools.used() end\n\
    function on_event() end\n\
    tools.called(tools.used())\n\
    local object = setmetatable({}, tools)\n\
    object:method()\n";

#[test]
fn a_program_uses_what_main_reaches() {
    check(
        &[("main.lua", MAIN), ("lib/tools.lua", TOOLS)],
        &[
            "planted",
            "planted_local",
            "planted_method",
            "planted_value",
        ],
        &["draw", "on_event"],
    );
}

#[test]
fn a_rock_offers_the_table_that_a_module_returns() {
    let rockspec = "package = 'tools'\nbuild = { type = 'builtin', modules = {} }\n";
    check(
        &[("tools-1.rockspec", rockspec), ("lib/tools.lua", TOOLS)],
        &["planted_value"],
        &[],
    );
}

#[test]
fn without_a_manifest_others_may_load_a_module() {
    let user = "local tools = require 'lib.tools'\ntools.used()\n";
    check(
        &[("lua/lib/tools.lua", TOOLS), ("plugin/a.lua", user)],
        &["planted_value"],
        &["called", "method", "planted", "planted_method"],
    );
}

#[test]
fn a_table_that_code_goes_through() {
    let main = "local handlers = {}\n\
        function handlers.open() end\n\
        local actions = {}\n\
        function actions.on_open() end\n\
        function actions.planted() end\n\
        local all = {}\n\
        function all.one() end\n\
        for name, run in pairs(all) do run(name) end\n\
        handlers[arg[1]]()\n\
        actions['on_' .. arg[1]]()\n";
    check(
        &[("main.lua", main)],
        &["planted"],
        &["on_open", "one", "open"],
    );
}

#[test]
fn only_tests_use_it() {
    let test = "local tools = require('lib.tools')\n\
        describe('tools', function() tools.planted() end)\n";
    let files = [
        ("main.lua", MAIN),
        ("lib/tools.lua", TOOLS),
        ("spec/tools_spec.lua", test),
    ];
    let report = analyze(write(&files).path());
    let planted = report.dead.iter().find(|finding| finding.name == "planted");
    assert_eq!(planted.expect("it").reason, "Only tests use it");
}

#[test]
fn a_function_can_be_a_key() {
    let main = "local function one() end\n\
        local function two() end\n\
        local function planted() end\n\
        local names = { [one] = 1, planted = 2 }\n\
        names[two] = 3\n\
        print(names)\n";
    check(&[("main.lua", main)], &["planted"], &[]);
}

#[test]
fn the_data_of_a_test_is_not_code() {
    let data = "local function answer() end\nlocal function other() end\n";
    let files = [
        ("main.lua", "print(1)\n"),
        ("tests/styles/two.lua", data),
        ("tests/test_two.lua", "local function planted() end\n"),
        ("docs/sample.lua", data),
    ];
    check(&files, &["planted"], &[]);
}

#[test]
fn a_file_that_takes_the_table_of_a_module() {
    let main = "local tools = require('lib.tools')\n\
        local other = require('lib.other')\n\
        for name, run in pairs(tools) do run() end\n\
        print(other)\nregister(require('lib.third'))\n";
    let module = |name: &str| format!("local M = {{}}\nfunction M.{name}() end\nreturn M\n");
    let files = [
        ("main.lua", main),
        ("lib/tools.lua", &module("by_loop")),
        ("lib/other.lua", &module("printed")),
        ("lib/third.lua", &module("registered")),
        ("lib/last.lua", &module("planted")),
        ("lib/user.lua", "require('lib.last')\nrequire('stub')\n"),
        ("lib/data/stub.lua", &module("in_a_stub")),
    ];
    check(
        &files,
        &["planted"],
        &["by_loop", "in_a_stub", "printed", "registered"],
    );
}

#[test]
fn a_table_that_a_function_returns() {
    let main = "local function make()\n\
          local events = {}\n\
          function events.on_end() end\n\
          return events\nend\n\
        parser(make())\n\
        local object = {}\n\
        function object.planted() end\n";
    check(&[("main.lua", main)], &["planted"], &["on_end"]);
}

#[test]
fn a_name_that_a_variable_holds() {
    let main = "local screen = {}\n\
        function screen:_handle_flush() end\n\
        function screen:planted() end\n\
        local handler = '_handle_' .. event\n\
        screen[handler]()\n";
    let other = "local buffer = window.child\nfunction buffer:on_changed() end\n";
    let maker = "buffer = {}\nbuffer.window = open_window()\n\
        function buffer.window:on_close() end\n";
    let files = [
        ("main.lua", other),
        ("maker.lua", maker),
        ("part.lua", main),
    ];
    check(
        &files,
        &[],
        &["_handle_flush", "on_changed", "on_close", "planted"],
    );
}

#[test]
fn a_string_in_a_test_names_a_helper() {
    let test = "local Car = {}\n\
        function Car.faster() end\n\
        function Car.planted() end\n\
        map_named_method('faster', cars)\n";
    let files = [("main.lua", "print(1)\n"), ("tests/test_car.lua", test)];
    check(&files, &["planted"], &[]);
}
