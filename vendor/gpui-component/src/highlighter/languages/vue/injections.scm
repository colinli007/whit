; The blocks are combined, so that they do not count against the limit on
; separate injections, which a long template before them may use up.

((script_element
  (start_tag) @_tag
  (raw_text) @injection.content)
 (#not-match? @_tag "\\slang\\s*=")
 (#set! injection.language "javascript")
 (#set! injection.combined))

((script_element
  (start_tag
    (attribute
      (attribute_name) @_name
      (quoted_attribute_value (attribute_value) @injection.language)))
  (raw_text) @injection.content)
 (#eq? @_name "lang")
 (#any-of? @injection.language "js" "ts" "tsx")
 (#set! injection.combined))

((script_element
  (start_tag
    (attribute
      (attribute_name) @_name
      (quoted_attribute_value (attribute_value) @_lang)))
  (raw_text) @injection.content)
 (#eq? @_name "lang")
 (#eq? @_lang "jsx")
 (#set! injection.language "javascript")
 (#set! injection.combined))

((style_element
  (start_tag) @_tag
  (raw_text) @injection.content)
 (#not-match? @_tag "\\slang\\s*=")
 (#set! injection.language "css")
 (#set! injection.combined))

((style_element
  (start_tag
    (attribute
      (attribute_name) @_name
      (quoted_attribute_value (attribute_value) @_lang)))
  (raw_text) @injection.content)
 (#eq? @_name "lang")
 (#any-of? @_lang "css" "scss" "less" "postcss")
 (#set! injection.language "css")
 (#set! injection.combined))

; Expressions are TypeScript whatever the script's language, each on its own:
; parsed together, one would run into the next.
((interpolation (raw_text) @injection.content)
 (#set! injection.language "typescript"))

((directive_attribute
  (quoted_attribute_value (attribute_value) @injection.content))
 (#set! injection.language "typescript"))
