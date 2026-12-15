// coverage:ignore-file
// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'types.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

T _$identity<T>(T value) => value;

final _privateConstructorUsedError = UnsupportedError(
  'It seems like you constructed your class using `MyClass._()`. This constructor is only meant to be used by freezed and you are not supposed to need it nor use it.\nPlease check the documentation here for more information: https://github.com/rrousselGit/freezed#adding-getters-and-methods-to-our-models',
);

/// @nodoc
mixin _$JobEvent {
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) => throw _privateConstructorUsedError;
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) => throw _privateConstructorUsedError;
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) => throw _privateConstructorUsedError;
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) => throw _privateConstructorUsedError;
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) => throw _privateConstructorUsedError;
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) => throw _privateConstructorUsedError;
}

/// @nodoc
abstract class $JobEventCopyWith<$Res> {
  factory $JobEventCopyWith(JobEvent value, $Res Function(JobEvent) then) =
      _$JobEventCopyWithImpl<$Res, JobEvent>;
}

/// @nodoc
class _$JobEventCopyWithImpl<$Res, $Val extends JobEvent>
    implements $JobEventCopyWith<$Res> {
  _$JobEventCopyWithImpl(this._value, this._then);

  // ignore: unused_field
  final $Val _value;
  // ignore: unused_field
  final $Res Function($Val) _then;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
}

/// @nodoc
abstract class _$$JobEvent_LogImplCopyWith<$Res> {
  factory _$$JobEvent_LogImplCopyWith(
    _$JobEvent_LogImpl value,
    $Res Function(_$JobEvent_LogImpl) then,
  ) = __$$JobEvent_LogImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String message});
}

/// @nodoc
class __$$JobEvent_LogImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_LogImpl>
    implements _$$JobEvent_LogImplCopyWith<$Res> {
  __$$JobEvent_LogImplCopyWithImpl(
    _$JobEvent_LogImpl _value,
    $Res Function(_$JobEvent_LogImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? message = null}) {
    return _then(
      _$JobEvent_LogImpl(
        message: null == message
            ? _value.message
            : message // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_LogImpl extends JobEvent_Log {
  const _$JobEvent_LogImpl({required this.message}) : super._();

  @override
  final String message;

  @override
  String toString() {
    return 'JobEvent.log(message: $message)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_LogImpl &&
            (identical(other.message, message) || other.message == message));
  }

  @override
  int get hashCode => Object.hash(runtimeType, message);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_LogImplCopyWith<_$JobEvent_LogImpl> get copyWith =>
      __$$JobEvent_LogImplCopyWithImpl<_$JobEvent_LogImpl>(this, _$identity);

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return log(message);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return log?.call(message);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (log != null) {
      return log(message);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return log(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return log?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (log != null) {
      return log(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Log extends JobEvent {
  const factory JobEvent_Log({required final String message}) =
      _$JobEvent_LogImpl;
  const JobEvent_Log._() : super._();

  String get message;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_LogImplCopyWith<_$JobEvent_LogImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_StatusImplCopyWith<$Res> {
  factory _$$JobEvent_StatusImplCopyWith(
    _$JobEvent_StatusImpl value,
    $Res Function(_$JobEvent_StatusImpl) then,
  ) = __$$JobEvent_StatusImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String status});
}

/// @nodoc
class __$$JobEvent_StatusImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_StatusImpl>
    implements _$$JobEvent_StatusImplCopyWith<$Res> {
  __$$JobEvent_StatusImplCopyWithImpl(
    _$JobEvent_StatusImpl _value,
    $Res Function(_$JobEvent_StatusImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? status = null}) {
    return _then(
      _$JobEvent_StatusImpl(
        status: null == status
            ? _value.status
            : status // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_StatusImpl extends JobEvent_Status {
  const _$JobEvent_StatusImpl({required this.status}) : super._();

  @override
  final String status;

  @override
  String toString() {
    return 'JobEvent.status(status: $status)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_StatusImpl &&
            (identical(other.status, status) || other.status == status));
  }

  @override
  int get hashCode => Object.hash(runtimeType, status);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_StatusImplCopyWith<_$JobEvent_StatusImpl> get copyWith =>
      __$$JobEvent_StatusImplCopyWithImpl<_$JobEvent_StatusImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return status(this.status);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return status?.call(this.status);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (status != null) {
      return status(this.status);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return status(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return status?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (status != null) {
      return status(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Status extends JobEvent {
  const factory JobEvent_Status({required final String status}) =
      _$JobEvent_StatusImpl;
  const JobEvent_Status._() : super._();

  String get status;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_StatusImplCopyWith<_$JobEvent_StatusImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_ProgressImplCopyWith<$Res> {
  factory _$$JobEvent_ProgressImplCopyWith(
    _$JobEvent_ProgressImpl value,
    $Res Function(_$JobEvent_ProgressImpl) then,
  ) = __$$JobEvent_ProgressImplCopyWithImpl<$Res>;
  @useResult
  $Res call({BigInt done, BigInt total});
}

/// @nodoc
class __$$JobEvent_ProgressImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_ProgressImpl>
    implements _$$JobEvent_ProgressImplCopyWith<$Res> {
  __$$JobEvent_ProgressImplCopyWithImpl(
    _$JobEvent_ProgressImpl _value,
    $Res Function(_$JobEvent_ProgressImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? done = null, Object? total = null}) {
    return _then(
      _$JobEvent_ProgressImpl(
        done: null == done
            ? _value.done
            : done // ignore: cast_nullable_to_non_nullable
                  as BigInt,
        total: null == total
            ? _value.total
            : total // ignore: cast_nullable_to_non_nullable
                  as BigInt,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_ProgressImpl extends JobEvent_Progress {
  const _$JobEvent_ProgressImpl({required this.done, required this.total})
    : super._();

  @override
  final BigInt done;
  @override
  final BigInt total;

  @override
  String toString() {
    return 'JobEvent.progress(done: $done, total: $total)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_ProgressImpl &&
            (identical(other.done, done) || other.done == done) &&
            (identical(other.total, total) || other.total == total));
  }

  @override
  int get hashCode => Object.hash(runtimeType, done, total);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_ProgressImplCopyWith<_$JobEvent_ProgressImpl> get copyWith =>
      __$$JobEvent_ProgressImplCopyWithImpl<_$JobEvent_ProgressImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return progress(done, total);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return progress?.call(done, total);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (progress != null) {
      return progress(done, total);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return progress(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return progress?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (progress != null) {
      return progress(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Progress extends JobEvent {
  const factory JobEvent_Progress({
    required final BigInt done,
    required final BigInt total,
  }) = _$JobEvent_ProgressImpl;
  const JobEvent_Progress._() : super._();

  BigInt get done;
  BigInt get total;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_ProgressImplCopyWith<_$JobEvent_ProgressImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_PhaseImplCopyWith<$Res> {
  factory _$$JobEvent_PhaseImplCopyWith(
    _$JobEvent_PhaseImpl value,
    $Res Function(_$JobEvent_PhaseImpl) then,
  ) = __$$JobEvent_PhaseImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String state, String nextAction, String runId});
}

/// @nodoc
class __$$JobEvent_PhaseImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_PhaseImpl>
    implements _$$JobEvent_PhaseImplCopyWith<$Res> {
  __$$JobEvent_PhaseImplCopyWithImpl(
    _$JobEvent_PhaseImpl _value,
    $Res Function(_$JobEvent_PhaseImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({
    Object? state = null,
    Object? nextAction = null,
    Object? runId = null,
  }) {
    return _then(
      _$JobEvent_PhaseImpl(
        state: null == state
            ? _value.state
            : state // ignore: cast_nullable_to_non_nullable
                  as String,
        nextAction: null == nextAction
            ? _value.nextAction
            : nextAction // ignore: cast_nullable_to_non_nullable
                  as String,
        runId: null == runId
            ? _value.runId
            : runId // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_PhaseImpl extends JobEvent_Phase {
  const _$JobEvent_PhaseImpl({
    required this.state,
    required this.nextAction,
    required this.runId,
  }) : super._();

  @override
  final String state;
  @override
  final String nextAction;
  @override
  final String runId;

  @override
  String toString() {
    return 'JobEvent.phase(state: $state, nextAction: $nextAction, runId: $runId)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_PhaseImpl &&
            (identical(other.state, state) || other.state == state) &&
            (identical(other.nextAction, nextAction) ||
                other.nextAction == nextAction) &&
            (identical(other.runId, runId) || other.runId == runId));
  }

  @override
  int get hashCode => Object.hash(runtimeType, state, nextAction, runId);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_PhaseImplCopyWith<_$JobEvent_PhaseImpl> get copyWith =>
      __$$JobEvent_PhaseImplCopyWithImpl<_$JobEvent_PhaseImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return phase(state, nextAction, runId);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return phase?.call(state, nextAction, runId);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (phase != null) {
      return phase(state, nextAction, runId);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return phase(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return phase?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (phase != null) {
      return phase(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Phase extends JobEvent {
  const factory JobEvent_Phase({
    required final String state,
    required final String nextAction,
    required final String runId,
  }) = _$JobEvent_PhaseImpl;
  const JobEvent_Phase._() : super._();

  String get state;
  String get nextAction;
  String get runId;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_PhaseImplCopyWith<_$JobEvent_PhaseImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_CompletedImplCopyWith<$Res> {
  factory _$$JobEvent_CompletedImplCopyWith(
    _$JobEvent_CompletedImpl value,
    $Res Function(_$JobEvent_CompletedImpl) then,
  ) = __$$JobEvent_CompletedImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String reportJson});
}

/// @nodoc
class __$$JobEvent_CompletedImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_CompletedImpl>
    implements _$$JobEvent_CompletedImplCopyWith<$Res> {
  __$$JobEvent_CompletedImplCopyWithImpl(
    _$JobEvent_CompletedImpl _value,
    $Res Function(_$JobEvent_CompletedImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? reportJson = null}) {
    return _then(
      _$JobEvent_CompletedImpl(
        reportJson: null == reportJson
            ? _value.reportJson
            : reportJson // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_CompletedImpl extends JobEvent_Completed {
  const _$JobEvent_CompletedImpl({required this.reportJson}) : super._();

  @override
  final String reportJson;

  @override
  String toString() {
    return 'JobEvent.completed(reportJson: $reportJson)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_CompletedImpl &&
            (identical(other.reportJson, reportJson) ||
                other.reportJson == reportJson));
  }

  @override
  int get hashCode => Object.hash(runtimeType, reportJson);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_CompletedImplCopyWith<_$JobEvent_CompletedImpl> get copyWith =>
      __$$JobEvent_CompletedImplCopyWithImpl<_$JobEvent_CompletedImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return completed(reportJson);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return completed?.call(reportJson);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (completed != null) {
      return completed(reportJson);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return completed(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return completed?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (completed != null) {
      return completed(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Completed extends JobEvent {
  const factory JobEvent_Completed({required final String reportJson}) =
      _$JobEvent_CompletedImpl;
  const JobEvent_Completed._() : super._();

  String get reportJson;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_CompletedImplCopyWith<_$JobEvent_CompletedImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_FailedImplCopyWith<$Res> {
  factory _$$JobEvent_FailedImplCopyWith(
    _$JobEvent_FailedImpl value,
    $Res Function(_$JobEvent_FailedImpl) then,
  ) = __$$JobEvent_FailedImplCopyWithImpl<$Res>;
  @useResult
  $Res call({BridgeError error});
}

/// @nodoc
class __$$JobEvent_FailedImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_FailedImpl>
    implements _$$JobEvent_FailedImplCopyWith<$Res> {
  __$$JobEvent_FailedImplCopyWithImpl(
    _$JobEvent_FailedImpl _value,
    $Res Function(_$JobEvent_FailedImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? error = null}) {
    return _then(
      _$JobEvent_FailedImpl(
        error: null == error
            ? _value.error
            : error // ignore: cast_nullable_to_non_nullable
                  as BridgeError,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_FailedImpl extends JobEvent_Failed {
  const _$JobEvent_FailedImpl({required this.error}) : super._();

  @override
  final BridgeError error;

  @override
  String toString() {
    return 'JobEvent.failed(error: $error)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_FailedImpl &&
            (identical(other.error, error) || other.error == error));
  }

  @override
  int get hashCode => Object.hash(runtimeType, error);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_FailedImplCopyWith<_$JobEvent_FailedImpl> get copyWith =>
      __$$JobEvent_FailedImplCopyWithImpl<_$JobEvent_FailedImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return failed(error);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return failed?.call(error);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (failed != null) {
      return failed(error);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return failed(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return failed?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (failed != null) {
      return failed(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Failed extends JobEvent {
  const factory JobEvent_Failed({required final BridgeError error}) =
      _$JobEvent_FailedImpl;
  const JobEvent_Failed._() : super._();

  BridgeError get error;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_FailedImplCopyWith<_$JobEvent_FailedImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_StepImplCopyWith<$Res> {
  factory _$$JobEvent_StepImplCopyWith(
    _$JobEvent_StepImpl value,
    $Res Function(_$JobEvent_StepImpl) then,
  ) = __$$JobEvent_StepImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String key, String state, String detail});
}

/// @nodoc
class __$$JobEvent_StepImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_StepImpl>
    implements _$$JobEvent_StepImplCopyWith<$Res> {
  __$$JobEvent_StepImplCopyWithImpl(
    _$JobEvent_StepImpl _value,
    $Res Function(_$JobEvent_StepImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? key = null, Object? state = null, Object? detail = null}) {
    return _then(
      _$JobEvent_StepImpl(
        key: null == key
            ? _value.key
            : key // ignore: cast_nullable_to_non_nullable
                  as String,
        state: null == state
            ? _value.state
            : state // ignore: cast_nullable_to_non_nullable
                  as String,
        detail: null == detail
            ? _value.detail
            : detail // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_StepImpl extends JobEvent_Step {
  const _$JobEvent_StepImpl({
    required this.key,
    required this.state,
    required this.detail,
  }) : super._();

  @override
  final String key;
  @override
  final String state;
  @override
  final String detail;

  @override
  String toString() {
    return 'JobEvent.step(key: $key, state: $state, detail: $detail)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_StepImpl &&
            (identical(other.key, key) || other.key == key) &&
            (identical(other.state, state) || other.state == state) &&
            (identical(other.detail, detail) || other.detail == detail));
  }

  @override
  int get hashCode => Object.hash(runtimeType, key, state, detail);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_StepImplCopyWith<_$JobEvent_StepImpl> get copyWith =>
      __$$JobEvent_StepImplCopyWithImpl<_$JobEvent_StepImpl>(this, _$identity);

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return step(key, state, detail);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return step?.call(key, state, detail);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (step != null) {
      return step(key, state, detail);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return step(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return step?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (step != null) {
      return step(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Step extends JobEvent {
  const factory JobEvent_Step({
    required final String key,
    required final String state,
    required final String detail,
  }) = _$JobEvent_StepImpl;
  const JobEvent_Step._() : super._();

  String get key;
  String get state;
  String get detail;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_StepImplCopyWith<_$JobEvent_StepImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_DeviceImplCopyWith<$Res> {
  factory _$$JobEvent_DeviceImplCopyWith(
    _$JobEvent_DeviceImpl value,
    $Res Function(_$JobEvent_DeviceImpl) then,
  ) = __$$JobEvent_DeviceImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String status, String name, String release, bool connected});
}

/// @nodoc
class __$$JobEvent_DeviceImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_DeviceImpl>
    implements _$$JobEvent_DeviceImplCopyWith<$Res> {
  __$$JobEvent_DeviceImplCopyWithImpl(
    _$JobEvent_DeviceImpl _value,
    $Res Function(_$JobEvent_DeviceImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({
    Object? status = null,
    Object? name = null,
    Object? release = null,
    Object? connected = null,
  }) {
    return _then(
      _$JobEvent_DeviceImpl(
        status: null == status
            ? _value.status
            : status // ignore: cast_nullable_to_non_nullable
                  as String,
        name: null == name
            ? _value.name
            : name // ignore: cast_nullable_to_non_nullable
                  as String,
        release: null == release
            ? _value.release
            : release // ignore: cast_nullable_to_non_nullable
                  as String,
        connected: null == connected
            ? _value.connected
            : connected // ignore: cast_nullable_to_non_nullable
                  as bool,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_DeviceImpl extends JobEvent_Device {
  const _$JobEvent_DeviceImpl({
    required this.status,
    required this.name,
    required this.release,
    required this.connected,
  }) : super._();

  @override
  final String status;
  @override
  final String name;
  @override
  final String release;
  @override
  final bool connected;

  @override
  String toString() {
    return 'JobEvent.device(status: $status, name: $name, release: $release, connected: $connected)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_DeviceImpl &&
            (identical(other.status, status) || other.status == status) &&
            (identical(other.name, name) || other.name == name) &&
            (identical(other.release, release) || other.release == release) &&
            (identical(other.connected, connected) ||
                other.connected == connected));
  }

  @override
  int get hashCode =>
      Object.hash(runtimeType, status, name, release, connected);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_DeviceImplCopyWith<_$JobEvent_DeviceImpl> get copyWith =>
      __$$JobEvent_DeviceImplCopyWithImpl<_$JobEvent_DeviceImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return device(this.status, name, release, connected);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return device?.call(this.status, name, release, connected);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (device != null) {
      return device(this.status, name, release, connected);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return device(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return device?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (device != null) {
      return device(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Device extends JobEvent {
  const factory JobEvent_Device({
    required final String status,
    required final String name,
    required final String release,
    required final bool connected,
  }) = _$JobEvent_DeviceImpl;
  const JobEvent_Device._() : super._();

  String get status;
  String get name;
  String get release;
  bool get connected;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_DeviceImplCopyWith<_$JobEvent_DeviceImpl> get copyWith =>
      throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_PullProgressImplCopyWith<$Res> {
  factory _$$JobEvent_PullProgressImplCopyWith(
    _$JobEvent_PullProgressImpl value,
    $Res Function(_$JobEvent_PullProgressImpl) then,
  ) = __$$JobEvent_PullProgressImplCopyWithImpl<$Res>;
  @useResult
  $Res call({BigInt bytesDone, double bytesPerSecond});
}

/// @nodoc
class __$$JobEvent_PullProgressImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_PullProgressImpl>
    implements _$$JobEvent_PullProgressImplCopyWith<$Res> {
  __$$JobEvent_PullProgressImplCopyWithImpl(
    _$JobEvent_PullProgressImpl _value,
    $Res Function(_$JobEvent_PullProgressImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({Object? bytesDone = null, Object? bytesPerSecond = null}) {
    return _then(
      _$JobEvent_PullProgressImpl(
        bytesDone: null == bytesDone
            ? _value.bytesDone
            : bytesDone // ignore: cast_nullable_to_non_nullable
                  as BigInt,
        bytesPerSecond: null == bytesPerSecond
            ? _value.bytesPerSecond
            : bytesPerSecond // ignore: cast_nullable_to_non_nullable
                  as double,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_PullProgressImpl extends JobEvent_PullProgress {
  const _$JobEvent_PullProgressImpl({
    required this.bytesDone,
    required this.bytesPerSecond,
  }) : super._();

  @override
  final BigInt bytesDone;
  @override
  final double bytesPerSecond;

  @override
  String toString() {
    return 'JobEvent.pullProgress(bytesDone: $bytesDone, bytesPerSecond: $bytesPerSecond)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_PullProgressImpl &&
            (identical(other.bytesDone, bytesDone) ||
                other.bytesDone == bytesDone) &&
            (identical(other.bytesPerSecond, bytesPerSecond) ||
                other.bytesPerSecond == bytesPerSecond));
  }

  @override
  int get hashCode => Object.hash(runtimeType, bytesDone, bytesPerSecond);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_PullProgressImplCopyWith<_$JobEvent_PullProgressImpl>
  get copyWith =>
      __$$JobEvent_PullProgressImplCopyWithImpl<_$JobEvent_PullProgressImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return pullProgress(bytesDone, bytesPerSecond);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return pullProgress?.call(bytesDone, bytesPerSecond);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (pullProgress != null) {
      return pullProgress(bytesDone, bytesPerSecond);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return pullProgress(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return pullProgress?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (pullProgress != null) {
      return pullProgress(this);
    }
    return orElse();
  }
}

abstract class JobEvent_PullProgress extends JobEvent {
  const factory JobEvent_PullProgress({
    required final BigInt bytesDone,
    required final double bytesPerSecond,
  }) = _$JobEvent_PullProgressImpl;
  const JobEvent_PullProgress._() : super._();

  BigInt get bytesDone;
  double get bytesPerSecond;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_PullProgressImplCopyWith<_$JobEvent_PullProgressImpl>
  get copyWith => throw _privateConstructorUsedError;
}

/// @nodoc
abstract class _$$JobEvent_PromptImplCopyWith<$Res> {
  factory _$$JobEvent_PromptImplCopyWith(
    _$JobEvent_PromptImpl value,
    $Res Function(_$JobEvent_PromptImpl) then,
  ) = __$$JobEvent_PromptImplCopyWithImpl<$Res>;
  @useResult
  $Res call({String promptId, BridgePromptKind kind, String planJson});
}

/// @nodoc
class __$$JobEvent_PromptImplCopyWithImpl<$Res>
    extends _$JobEventCopyWithImpl<$Res, _$JobEvent_PromptImpl>
    implements _$$JobEvent_PromptImplCopyWith<$Res> {
  __$$JobEvent_PromptImplCopyWithImpl(
    _$JobEvent_PromptImpl _value,
    $Res Function(_$JobEvent_PromptImpl) _then,
  ) : super(_value, _then);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @pragma('vm:prefer-inline')
  @override
  $Res call({
    Object? promptId = null,
    Object? kind = null,
    Object? planJson = null,
  }) {
    return _then(
      _$JobEvent_PromptImpl(
        promptId: null == promptId
            ? _value.promptId
            : promptId // ignore: cast_nullable_to_non_nullable
                  as String,
        kind: null == kind
            ? _value.kind
            : kind // ignore: cast_nullable_to_non_nullable
                  as BridgePromptKind,
        planJson: null == planJson
            ? _value.planJson
            : planJson // ignore: cast_nullable_to_non_nullable
                  as String,
      ),
    );
  }
}

/// @nodoc

class _$JobEvent_PromptImpl extends JobEvent_Prompt {
  const _$JobEvent_PromptImpl({
    required this.promptId,
    required this.kind,
    required this.planJson,
  }) : super._();

  @override
  final String promptId;
  @override
  final BridgePromptKind kind;
  @override
  final String planJson;

  @override
  String toString() {
    return 'JobEvent.prompt(promptId: $promptId, kind: $kind, planJson: $planJson)';
  }

  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        (other.runtimeType == runtimeType &&
            other is _$JobEvent_PromptImpl &&
            (identical(other.promptId, promptId) ||
                other.promptId == promptId) &&
            (identical(other.kind, kind) || other.kind == kind) &&
            (identical(other.planJson, planJson) ||
                other.planJson == planJson));
  }

  @override
  int get hashCode => Object.hash(runtimeType, promptId, kind, planJson);

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  @override
  @pragma('vm:prefer-inline')
  _$$JobEvent_PromptImplCopyWith<_$JobEvent_PromptImpl> get copyWith =>
      __$$JobEvent_PromptImplCopyWithImpl<_$JobEvent_PromptImpl>(
        this,
        _$identity,
      );

  @override
  @optionalTypeArgs
  TResult when<TResult extends Object?>({
    required TResult Function(String message) log,
    required TResult Function(String status) status,
    required TResult Function(BigInt done, BigInt total) progress,
    required TResult Function(String state, String nextAction, String runId)
    phase,
    required TResult Function(String reportJson) completed,
    required TResult Function(BridgeError error) failed,
    required TResult Function(String key, String state, String detail) step,
    required TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )
    device,
    required TResult Function(BigInt bytesDone, double bytesPerSecond)
    pullProgress,
    required TResult Function(
      String promptId,
      BridgePromptKind kind,
      String planJson,
    )
    prompt,
  }) {
    return prompt(promptId, kind, planJson);
  }

  @override
  @optionalTypeArgs
  TResult? whenOrNull<TResult extends Object?>({
    TResult? Function(String message)? log,
    TResult? Function(String status)? status,
    TResult? Function(BigInt done, BigInt total)? progress,
    TResult? Function(String state, String nextAction, String runId)? phase,
    TResult? Function(String reportJson)? completed,
    TResult? Function(BridgeError error)? failed,
    TResult? Function(String key, String state, String detail)? step,
    TResult? Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult? Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult? Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
  }) {
    return prompt?.call(promptId, kind, planJson);
  }

  @override
  @optionalTypeArgs
  TResult maybeWhen<TResult extends Object?>({
    TResult Function(String message)? log,
    TResult Function(String status)? status,
    TResult Function(BigInt done, BigInt total)? progress,
    TResult Function(String state, String nextAction, String runId)? phase,
    TResult Function(String reportJson)? completed,
    TResult Function(BridgeError error)? failed,
    TResult Function(String key, String state, String detail)? step,
    TResult Function(
      String status,
      String name,
      String release,
      bool connected,
    )?
    device,
    TResult Function(BigInt bytesDone, double bytesPerSecond)? pullProgress,
    TResult Function(String promptId, BridgePromptKind kind, String planJson)?
    prompt,
    required TResult orElse(),
  }) {
    if (prompt != null) {
      return prompt(promptId, kind, planJson);
    }
    return orElse();
  }

  @override
  @optionalTypeArgs
  TResult map<TResult extends Object?>({
    required TResult Function(JobEvent_Log value) log,
    required TResult Function(JobEvent_Status value) status,
    required TResult Function(JobEvent_Progress value) progress,
    required TResult Function(JobEvent_Phase value) phase,
    required TResult Function(JobEvent_Completed value) completed,
    required TResult Function(JobEvent_Failed value) failed,
    required TResult Function(JobEvent_Step value) step,
    required TResult Function(JobEvent_Device value) device,
    required TResult Function(JobEvent_PullProgress value) pullProgress,
    required TResult Function(JobEvent_Prompt value) prompt,
  }) {
    return prompt(this);
  }

  @override
  @optionalTypeArgs
  TResult? mapOrNull<TResult extends Object?>({
    TResult? Function(JobEvent_Log value)? log,
    TResult? Function(JobEvent_Status value)? status,
    TResult? Function(JobEvent_Progress value)? progress,
    TResult? Function(JobEvent_Phase value)? phase,
    TResult? Function(JobEvent_Completed value)? completed,
    TResult? Function(JobEvent_Failed value)? failed,
    TResult? Function(JobEvent_Step value)? step,
    TResult? Function(JobEvent_Device value)? device,
    TResult? Function(JobEvent_PullProgress value)? pullProgress,
    TResult? Function(JobEvent_Prompt value)? prompt,
  }) {
    return prompt?.call(this);
  }

  @override
  @optionalTypeArgs
  TResult maybeMap<TResult extends Object?>({
    TResult Function(JobEvent_Log value)? log,
    TResult Function(JobEvent_Status value)? status,
    TResult Function(JobEvent_Progress value)? progress,
    TResult Function(JobEvent_Phase value)? phase,
    TResult Function(JobEvent_Completed value)? completed,
    TResult Function(JobEvent_Failed value)? failed,
    TResult Function(JobEvent_Step value)? step,
    TResult Function(JobEvent_Device value)? device,
    TResult Function(JobEvent_PullProgress value)? pullProgress,
    TResult Function(JobEvent_Prompt value)? prompt,
    required TResult orElse(),
  }) {
    if (prompt != null) {
      return prompt(this);
    }
    return orElse();
  }
}

abstract class JobEvent_Prompt extends JobEvent {
  const factory JobEvent_Prompt({
    required final String promptId,
    required final BridgePromptKind kind,
    required final String planJson,
  }) = _$JobEvent_PromptImpl;
  const JobEvent_Prompt._() : super._();

  String get promptId;
  BridgePromptKind get kind;
  String get planJson;

  /// Create a copy of JobEvent
  /// with the given fields replaced by the non-null parameter values.
  @JsonKey(includeFromJson: false, includeToJson: false)
  _$$JobEvent_PromptImplCopyWith<_$JobEvent_PromptImpl> get copyWith =>
      throw _privateConstructorUsedError;
}
