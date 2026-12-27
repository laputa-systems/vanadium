($root + "/Tests/LibWeb/TestInlineStyle.cpp") as $source |
"Tests/LibWeb/CMakeFiles/TestLibWeb.dir/TestInlineStyle.cpp.o" as $object |
[.[] | select(.file == $source and .directory == $build and .output == ($build + "/" + $object))] |
select(length == 1) | .[0].command |
select(test("^[a-zA-Z0-9_.,/:+= -]+$")) |
split(" -o ") | select(length == 2 and .[1] == ($object + " -c " + $source)) |
.[0] | split(" ") | select(.[0] == $cxx) | .[1:][]
