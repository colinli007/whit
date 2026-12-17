; Split along the scopes of Volar's TextMate grammar, VS Code's Vue extension.
; For one node, the first matching pattern wins.

(comment) @comment

; The tags of a component's script and style blocks stand out from the rest.
(script_element (_ (tag_name) @keyword))
(style_element (_ (tag_name) @keyword))
(tag_name) @tag
(erroneous_end_tag_name) @tag

["<" ">" "</" "/>"] @tag.delimiter

(attribute_name) @attribute
(attribute (attribute_value) @string)
(attribute (quoted_attribute_value) @string)

((directive_name) @keyword
 (#any-of? @keyword "v-if" "v-else-if" "v-else" "v-for"))
(directive_name) @attribute
(directive_value) @attribute
(directive_modifier) @attribute
(dynamic_directive_inner_value) @variable

; The quotes only: the value is an expression, see injections.scm.
(directive_attribute (quoted_attribute_value ["\"" "'"] @string))

; On elements, but not on `<template>` and the blocks, the punctuation is part
; of the attribute, that of the expression too.
(element (_ (attribute "=" @attribute)))
(element (_ (directive_attribute ["=" ":" "." "@" "#"] @attribute)))
(element (_ (directive_attribute (dynamic_directive_value ["[" "]"] @attribute))))
(element (_ (directive_attribute (directive_modifiers "." @attribute))))
(element (_ (directive_attribute (quoted_attribute_value (attribute_value) @attribute))))
