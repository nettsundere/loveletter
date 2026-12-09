// Draw a line with Core Text, the engine AppKit draws text with, at each
// size given, black on white in a grey bitmap context with the context's
// defaults (font smoothing on, as a window draws it), and print each
// picture's ink: the sum over its pixels of how dark each is, 0 for paper
// and 1 for black, as JSON {"<size>": ink}. Used by tests/cli/text_density.rs
// and tests/cli/web_fonts.rs (Core Text reads a WOFF2 as Safari does).
//
// Usage: xcrun swift core_text_draw.swift font.ttf "text" 12 14 16
import CoreGraphics
import CoreText
import Foundation

let args = CommandLine.arguments
guard args.count >= 4 else {
    FileHandle.standardError.write("usage: core_text_draw.swift font.ttf text size...\n".data(using: .utf8)!)
    exit(2)
}
let url = URL(fileURLWithPath: args[1]) as CFURL
guard let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url) as? [CTFontDescriptor],
      let descriptor = descriptors.first else {
    FileHandle.standardError.write("Core Text cannot read \(args[1])\n".data(using: .utf8)!)
    exit(1)
}
var inks: [String: Double] = [:]
for size in args[3...] {
    guard let px = Double(size) else { exit(2) }
    let font = CTFontCreateWithFontDescriptor(descriptor, CGFloat(px), nil)
    // Black: gray 0 is 0 in every grey space, so no colour conversion
    // lightens the ink.
    let attributes: [NSAttributedString.Key: Any] = [
        NSAttributedString.Key(kCTFontAttributeName as String): font,
        NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(gray: 0, alpha: 1),
    ]
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: args[2], attributes: attributes))
    let width = Int(ceil(CTLineGetTypographicBounds(line, nil, nil, nil) + 2 * px))
    let height = Int(ceil(3 * px))
    guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                  bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
                                  bitmapInfo: CGImageAlphaInfo.none.rawValue),
          let data = context.data else { exit(1) }
    context.setFillColor(gray: 1, alpha: 1)
    context.fill(CGRect(x: 0, y: 0, width: width, height: height))
    // The line's start on a pixel column and its baseline on a pixel row,
    // as `render text --size` sets a line.
    context.textPosition = CGPoint(x: px.rounded(), y: px.rounded())
    CTLineDraw(line, context)
    let pixels = data.bindMemory(to: UInt8.self, capacity: width * height)
    var ink = 0.0
    for i in 0..<(width * height) {
        ink += Double(255 - pixels[i]) / 255
    }
    inks[size] = ink
}
let json = try JSONSerialization.data(withJSONObject: inks, options: [.sortedKeys])
print(String(data: json, encoding: .utf8)!)
