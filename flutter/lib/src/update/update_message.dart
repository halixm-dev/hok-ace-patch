import '../generated/strings.g.dart';

/// An update message that is looked up when it is shown, so it follows a language change.
typedef UpdateMessage = String Function(AceStrings strings);
