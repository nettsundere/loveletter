// Shape a line with Core Text, the engine AppKit draws text with, and print
// each glyph's name and position as JSON, in font units (the font is set at
// one point per unit). Used by tests/joined_ink.rs, tests/locale_forms.rs
// and tests/vertical.rs.
//
// Usage: xcrun swift core_text_shape.swift font.ttf "text" [language] [--vertical]
// The language is a BCP 47 tag (ja, zh-Hant): the text is tagged with it,
// so the font's own forms for that language (`locl`) apply. `--vertical`
// sets the text as a column (kCTVerticalFormsAttributeName): the font's
// vertical forms (`vert`) and vertical advances (`vmtx`) apply, and each
// glyph's y is its place down the column.
import CoreText
import Foundation

var args = CommandLine.arguments
let vertical = args.contains("--vertical")
args.removeAll { $0 == "--vertical" }
guard args.count == 3 || args.count == 4 else {
    FileHandle.standardError.write("usage: core_text_shape.swift font.ttf text [language] [--vertical]\n".data(using: .utf8)!)
    exit(2)
}
let url = URL(fileURLWithPath: args[1]) as CFURL
guard let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url) as? [CTFontDescriptor],
      let descriptor = descriptors.first else {
    FileHandle.standardError.write("Core Text cannot read \(args[1])\n".data(using: .utf8)!)
    exit(1)
}
let probe = CTFontCreateWithFontDescriptor(descriptor, 12, nil)
let upm = CGFloat(CTFontGetUnitsPerEm(probe))
let font = CTFontCreateWithFontDescriptor(descriptor, upm, nil)
var attributes: [NSAttributedString.Key: Any] = [
    NSAttributedString.Key(kCTFontAttributeName as String): font,
]
if args.count == 4 {
    attributes[NSAttributedString.Key(kCTLanguageAttributeName as String)] = args[3]
}
if vertical {
    attributes[NSAttributedString.Key(kCTVerticalFormsAttributeName as String)] = true
}
let text = NSAttributedString(string: args[2], attributes: attributes)
let line = CTLineCreateWithAttributedString(text)
var out: [[String: Any]] = []
for run in CTLineGetGlyphRuns(line) as! [CTRun] {
    let n = CTRunGetGlyphCount(run)
    var glyphs = [CGGlyph](repeating: 0, count: n)
    var positions = [CGPoint](repeating: .zero, count: n)
    CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
    CTRunGetPositions(run, CFRange(location: 0, length: 0), &positions)
    for i in 0..<n {
        let name = (CTFontCopyNameForGlyph(font, glyphs[i]) as String?) ?? "gid\(glyphs[i])"
        out.append(["glyph": name, "x": Double(positions[i].x), "y": Double(positions[i].y)])
    }
}
let json = try! JSONSerialization.data(withJSONObject: out)
FileHandle.standardOutput.write(json)
