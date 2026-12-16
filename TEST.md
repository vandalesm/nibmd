---
title: "NibMD Markdown rendering test"
description: "Preview examples for Markdown and math."
tags:
  - markdown
  - rendering
draft: false
---

# NibMD Markdown rendering test

This paragraph contains **bold**, *italics*, ***bold italics***, ~~strikethrough~~,
and `inline code`. Superscript uses x^2^ and subscript uses H~2~O. The same paragraph continues on this source line.

This is a separate paragraph. Here is a [link to the user guide](docs/user-guide.md)
and a [reference link][guide]. An autolink looks like <https://example.org>.

This line ends with a hard break.\
This line starts directly below it.

[guide]: docs/user-guide.md "NibMD user guide"

## Heading level 2

### Heading level 3

#### Heading level 4

##### Heading level 5

###### Heading level 6

Setext heading level 1
======================

Setext heading level 2
----------------------

## Image

![A small rising line chart][chart]

## Lists and quotations

- A bullet with **bold text**
  - A nested bullet with `inline code`
- Another bullet

1. First item
1. Second item
   1. Nested numbered item
   1. Another nested item

- [ ] An open task
- [x] A completed task

> A block quotation with *emphasis*.
>
> > A nested quotation.

Markdown

: A lightweight markup language.

A statement with a footnote.[^detail]

[^detail]: Footnotes can contain **formatted text**.

---

## Table

| Left-aligned | Centered | Right-aligned |
| :--- | :---: | ---: |
| **Bold** and *italic* | `a\|b` | 123 |
| Café and 日本語 | [Guide][guide] | 4,567 |
| A longer cell that can wrap when the preview window is narrow | ~~old~~ | 9 |

## Code blocks

### HTML

```html
<article class="sample">
  <h1>Hello, NibMD</h1>
  <p>Markdown preview</p>
</article>
```

### JSON

```json
{
  "name": "NibMD",
  "enabled": true,
  "count": 3,
  "formats": ["markdown", "mermaid"]
}
```

### JavaScript

```javascript
const greet = (name) => {
  // Template literal with interpolation
  return `Hello, ${name}!`;
};
console.log(greet("NibMD"));
```

### TOML

```toml
# Preview settings
[preview]
theme = "dark"
width = 72
enabled = true
```

### Rust

```rust
fn main() {
    let labels = ["Café", "日本語"];
    for label in labels {
        println!("{label}");
    }
}
```

### Shell

```sh
#!/bin/sh
name="NibMD"
printf 'Hello, %s!\n' "$name"
```

### XML

```xml
<?xml version="1.0" encoding="UTF-8"?>
<catalog>
  <entry id="1">Café &amp; tea</entry>
</catalog>
```

### Python

```python
def square(value: float) -> float:
    """Return the square of a value."""
    return value ** 2

print(square(3.5))
```

### C

```c
#include <stdio.h>

int main(void) {
    const int count = 3;
    printf("Count: %d\n", count);
    return 0;
}
```

### C++

```cpp
#include <iostream>
#include <string_view>

int main() {
    constexpr std::string_view name = "NibMD";
    std::cout << "Hello, " << name << '\n';
}
```

### Java

```java
public class Hello {
    public static void main(String[] args) {
        System.out.println("Hello, NibMD");
    }
}
```

### Plain and indented code

```
This fenced block has no language.
```

    Indented code keeps its spaces and literal *asterisks*.

## Mermaid diagrams

```mermaid
flowchart TD
    A[Open a Markdown file] --> B{Choose a mode}
    B -->|Read| C[Preview]
    B -->|Edit| D[Neovim]
    D --> C
```

```mermaid
sequenceDiagram
    participant R as Reader
    participant N as NibMD
    R->>N: Open TEST.md
    N-->>R: Show rendered preview
```

## Scientific formulas and equations

Inline math includes Einstein’s $E = mc^2$, a chemical formula $\mathrm{H_2O}$,
and the Greek quantity $\alpha + \beta$.

The quadratic formula uses fractions and square roots.

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

A definite integral and a finite sum use limits.

$$
\int_0^1 x^2\,dx = \frac{1}{3}
\qquad
\sum_{k=1}^{n} k = \frac{n(n+1)}{2}
$$

A matrix uses aligned rows and columns.

$$
A = \begin{pmatrix}
1 & 2 \\
3 & 4
\end{pmatrix}
$$

[chart]: data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAGAAAAA2CAIAAAC3LQuFAAAA7klEQVR4nO3Xuw1CQQxE0dcENVEBKTkFUDYxyQsICPkI1uud8XikW4B1pAm83e67+9IGv4A8AxnIQEig4+kCP9FA1BloP5yvBvpI88xA710MFKLpBTRA0wLo1eV3GnGgoIsy0CwaQaC5NDpAGS4iQKk0tYEW0JQEWuZSD2g9TRkgFA07ENaFGoiEhhGIioYIKP5SygLRuuCB+GkwQMxrAgPVclkKVJQmHajcmtYBCbhkASnRzATSWFMKkKrLBCB5mkEg4TVFgVq5/AfUk2YQCH4xKRD8UGqgzhkoDNSnESBnIAMZyEAGIs5ABjJQag+kMtSQqKsoOQAAAABJRU5ErkJggg==
