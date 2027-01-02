package com.openrustbot.kit

import java.math.BigDecimal
import java.math.RoundingMode

/** What the field holds until the person changes it: a switch is off and a counter at its least. */
val FormField.start: String
    get() = value ?: when (kind) {
        FieldKind.Checkbox -> "no"
        FieldKind.Counter -> (min ?: 0).toString()
        else -> ""
    }

/**
 * A number as people write it: whichever of a comma and a point comes last is the decimal mark (`1.250,75`,
 * `1,250.75`), as the server reads it.
 */
fun number(written: String): BigDecimal? {
    val w = written.filterNot(Char::isWhitespace)
    val comma = w.lastIndexOf(',')
    val point = w.lastIndexOf('.')
    val plain = when {
        comma >= 0 && comma > point -> w.replace(".", "").replace(',', '.')
        comma >= 0 -> w.replace(",", "")
        else -> w
    }
    // Written out in full a huge power of ten is millions of digits.
    return plain.takeIf { it.length <= 40 && 'e' !in it.lowercase() }?.toBigDecimalOrNull()
}

/** The sum of a form's fields, with at most two decimals. */
fun sum(written: List<String>): BigDecimal =
    written.fold(BigDecimal.ZERO) { all, one -> all + (number(one) ?: BigDecimal.ZERO) }.setScale(2, RoundingMode.HALF_UP).stripTrailingZeros()

/** What the card sends: for each question the options picked or the words written, and for each field what it holds. */
fun CardSpec.values(answers: CardAnswers): List<CardValue> = when (this) {
    is CardSpecQuestion -> questions.map { q ->
        val options = q.options.orEmpty()
        val picked = answers.chosen[q.id].orEmpty()
        CardValue(q.id, if (options.isEmpty()) listOf(answers.written[q.id].orEmpty()) else options.map { it.id }.filter { it in picked })
    }
    is CardSpecForm -> fields.map { CardValue(it.id, listOf(answers.written[it.id] ?: it.start)) }
    else -> emptyList()
}

/** The card's one question when a press on an option, or the field of a secret, answers it with no button to send. */
val CardSpec.single: CardQuestion?
    get() = (this as? CardSpecQuestion)?.questions?.singleOrNull()?.takeIf { it.multiple != true && (!it.options.isNullOrEmpty() || it.secret == true) }

/** The card asks one secret, which the message field takes: what is written goes to the card only. */
val Card.secretQuestion: CardQuestion?
    get() = (spec as? CardSpecQuestion)?.questions?.singleOrNull()?.takeIf { it.secret == true }
