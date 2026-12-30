enum AceLocale {
  en('en'),
  id('id');

  const AceLocale(this.code);
  final String code;

  static AceLocale fromCode(String code) =>
      code == 'id' ? AceLocale.id : AceLocale.en;
}

class AceStrings {
  const AceStrings(this.locale);

  final AceLocale locale;

  String lookup(String key, [Map<String, String> values = const {}]) {
    final entry = _table[key];
    if (entry == null) {
      return key;
    }
    var text = entry[locale] ?? entry[AceLocale.en] ?? key;
    for (final pair in values.entries) {
      text = text.replaceAll('{${pair.key}}', pair.value);
    }
    return text;
  }

  String formatError(
    List<String> keys,
    Map<String, String> values,
    String fallbackDetail,
  ) {
    if (keys.isEmpty) {
      return fallbackDetail;
    }
    return keys.map((key) => lookup(key, values)).join('\n\n');
  }

