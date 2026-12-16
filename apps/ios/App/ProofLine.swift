import OrbKit
import SwiftUI

/// What a bot's turn did, as the server saw it, as one quiet line under its answer: a mark and a name for each thing,
/// with the goal the bot set and how many of its checks were met first. The marks need no words of any language.
struct ProofLine: View {
    let proof: PartProof

    var line: String {
        var out: [String] = []
        if let goal = proof.goal {
            out.append("🎯 \(goal.text) \(goal.checks.filter(\.met).count)/\(goal.checks.count)")
        }
        // A mark stays with its name when the line wraps.
        out += proof.items.map { "\(mark($0.kind))\u{00A0}\($0.text)" }
        if let more = proof.more, more > 0 { out.append("+\(more)") }
        return out.joined(separator: " · ")
    }

    var body: some View {
        Text(line)
            .font(.system(size: 13))
            .foregroundStyle(Palette.mutedText)
            .padding(.horizontal, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    func mark(_ kind: ProofKind) -> String {
        switch kind {
        case .file: "📄"
        case .task: "☑"
        case .routine: "🔁"
        case .mail: "✉"
        case .action: "⚡"
        case .unknown: "•"
        }
    }
}
