/* The part of Godot's extension interface (4.7 and newer) that bgd_shim.c uses.
 *
 * The names are the engine's own, so the shim also compiles against the full
 * gdextension_interface.h that Godot writes: define BGD_ENGINE_HEADER to check that both agree.
 */
#ifndef BGD_GODOT_H
#define BGD_GODOT_H
#include <stddef.h>
#include <stdint.h>

typedef int64_t GDExtensionInt;
typedef uint8_t GDExtensionBool;
typedef uint64_t GDObjectInstanceID;

/* All of these are opaque addresses. "Const" ones are only read. */
typedef void *GDExtensionVariantPtr, *GDExtensionUninitializedVariantPtr, *GDExtensionStringNamePtr;
typedef void *GDExtensionUninitializedStringNamePtr, *GDExtensionStringPtr, *GDExtensionUninitializedStringPtr;
typedef void *GDExtensionObjectPtr, *GDExtensionTypePtr, *GDExtensionUninitializedTypePtr, *GDExtensionRefPtr;
typedef void *GDExtensionClassInstancePtr, *GDExtensionClassLibraryPtr;
typedef const void *GDExtensionConstVariantPtr, *GDExtensionConstStringNamePtr, *GDExtensionConstStringPtr;
typedef const void *GDExtensionConstObjectPtr, *GDExtensionConstTypePtr, *GDExtensionConstRefPtr, *GDExtensionMethodBindPtr;

/* Enums cross the interface as int, so plain numbers do. */
typedef int GDExtensionVariantType;
typedef int GDExtensionVariantOperator;
typedef int GDExtensionClassMethodArgumentMetadata;
typedef int GDExtensionInitializationLevel;
enum { GDEXTENSION_INITIALIZATION_SCENE = 2, GDEXTENSION_INITIALIZATION_EDITOR = 3 };
enum { GDEXTENSION_METHOD_FLAGS_DEFAULT = 1, GDEXTENSION_METHOD_FLAG_CONST = 4, GDEXTENSION_METHOD_FLAG_STATIC = 32 };

typedef enum {
	GDEXTENSION_CALL_OK = 0,
	GDEXTENSION_CALL_ERROR_INVALID_METHOD = 1,
	GDEXTENSION_CALL_ERROR_INVALID_ARGUMENT = 2,
	GDEXTENSION_CALL_ERROR_TOO_MANY_ARGUMENTS = 3,
	GDEXTENSION_CALL_ERROR_TOO_FEW_ARGUMENTS = 4,
	GDEXTENSION_CALL_ERROR_INSTANCE_IS_NULL = 5,
	GDEXTENSION_CALL_ERROR_METHOD_NOT_CONST = 6
} GDExtensionCallErrorType;
typedef struct { GDExtensionCallErrorType error; int32_t argument, expected; } GDExtensionCallError;

/* Functions that the engine hands out. */
typedef void (*GDExtensionVariantFromTypeConstructorFunc)(GDExtensionUninitializedVariantPtr, GDExtensionTypePtr);
typedef void (*GDExtensionTypeFromVariantConstructorFunc)(GDExtensionUninitializedTypePtr, GDExtensionVariantPtr);
typedef void *(*GDExtensionVariantGetInternalPtrFunc)(GDExtensionVariantPtr);
typedef void (*GDExtensionPtrOperatorEvaluator)(GDExtensionConstTypePtr left, GDExtensionConstTypePtr right, GDExtensionTypePtr ret);
typedef void (*GDExtensionPtrBuiltInMethod)(GDExtensionTypePtr base, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret, int32_t count);
typedef void (*GDExtensionPtrConstructor)(GDExtensionUninitializedTypePtr base, const GDExtensionConstTypePtr *args);
typedef void (*GDExtensionPtrDestructor)(GDExtensionTypePtr base);
typedef void (*GDExtensionPtrUtilityFunction)(GDExtensionTypePtr ret, const GDExtensionConstTypePtr *args, int32_t count);

typedef struct {
	GDExtensionVariantType type;
	GDExtensionStringNamePtr name, class_name;
	uint32_t hint;
	GDExtensionStringPtr hint_string;
	uint32_t usage;
} GDExtensionPropertyInfo;

/* A class that an extension adds. */
typedef GDExtensionBool (*GDExtensionClassSet)(GDExtensionClassInstancePtr, GDExtensionConstStringNamePtr name, GDExtensionConstVariantPtr value);
typedef GDExtensionBool (*GDExtensionClassGet)(GDExtensionClassInstancePtr, GDExtensionConstStringNamePtr name, GDExtensionVariantPtr ret);
typedef const GDExtensionPropertyInfo *(*GDExtensionClassGetPropertyList)(GDExtensionClassInstancePtr, uint32_t *count);
typedef void (*GDExtensionClassFreePropertyList2)(GDExtensionClassInstancePtr, const GDExtensionPropertyInfo *list, uint32_t count);
typedef GDExtensionBool (*GDExtensionClassPropertyCanRevert)(GDExtensionClassInstancePtr, GDExtensionConstStringNamePtr name);
typedef GDExtensionBool (*GDExtensionClassPropertyGetRevert)(GDExtensionClassInstancePtr, GDExtensionConstStringNamePtr name, GDExtensionVariantPtr ret);
typedef GDExtensionBool (*GDExtensionClassValidateProperty)(GDExtensionClassInstancePtr, GDExtensionPropertyInfo *property);
typedef void (*GDExtensionClassNotification2)(GDExtensionClassInstancePtr, int32_t what, GDExtensionBool reversed);
typedef void (*GDExtensionClassToString)(GDExtensionClassInstancePtr, GDExtensionBool *valid, GDExtensionStringPtr out);
typedef void (*GDExtensionClassReference)(GDExtensionClassInstancePtr);
typedef void (*GDExtensionClassUnreference)(GDExtensionClassInstancePtr);
/* A RefCounted object comes back with a reference count of one, which the caller owns. */
typedef GDExtensionObjectPtr (*GDExtensionClassCreateInstance3)(void *data, GDExtensionBool notify_postinitialize);
typedef void (*GDExtensionClassFreeInstance)(void *data, GDExtensionClassInstancePtr);
typedef GDExtensionClassInstancePtr (*GDExtensionClassRecreateInstance)(void *data, GDExtensionObjectPtr object);
typedef void (*GDExtensionClassCallVirtual)(GDExtensionClassInstancePtr, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret);
typedef GDExtensionClassCallVirtual (*GDExtensionClassGetVirtual2)(void *data, GDExtensionConstStringNamePtr name, uint32_t hash);
typedef void *(*GDExtensionClassGetVirtualCallData2)(void *data, GDExtensionConstStringNamePtr name, uint32_t hash);
typedef void (*GDExtensionClassCallVirtualWithData)(GDExtensionClassInstancePtr, GDExtensionConstStringNamePtr name, void *call_data, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret);

typedef struct {
	GDExtensionBool is_virtual, is_abstract, is_exposed, is_runtime;
	GDExtensionConstStringPtr icon_path;
	GDExtensionClassSet set_func;
	GDExtensionClassGet get_func;
	GDExtensionClassGetPropertyList get_property_list_func;
	GDExtensionClassFreePropertyList2 free_property_list_func;
	GDExtensionClassPropertyCanRevert property_can_revert_func;
	GDExtensionClassPropertyGetRevert property_get_revert_func;
	GDExtensionClassValidateProperty validate_property_func;
	GDExtensionClassNotification2 notification_func;
	GDExtensionClassToString to_string_func;
	GDExtensionClassReference reference_func;
	GDExtensionClassUnreference unreference_func;
	GDExtensionClassCreateInstance3 create_instance_func;
	GDExtensionClassFreeInstance free_instance_func;
	GDExtensionClassRecreateInstance recreate_instance_func;
	GDExtensionClassGetVirtual2 get_virtual_func;
	GDExtensionClassGetVirtualCallData2 get_virtual_call_data_func;
	GDExtensionClassCallVirtualWithData call_virtual_with_data_func;
	void *class_userdata;
} GDExtensionClassCreationInfo6;

typedef void (*GDExtensionClassMethodCall)(void *data, GDExtensionClassInstancePtr, const GDExtensionConstVariantPtr *args, GDExtensionInt count, GDExtensionVariantPtr ret, GDExtensionCallError *error);
typedef void (*GDExtensionClassMethodPtrCall)(void *data, GDExtensionClassInstancePtr, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret);
typedef struct {
	GDExtensionStringNamePtr name;
	void *method_userdata;
	GDExtensionClassMethodCall call_func;
	GDExtensionClassMethodPtrCall ptrcall_func;
	uint32_t method_flags;
	GDExtensionBool has_return_value;
	GDExtensionPropertyInfo *return_value_info;
	GDExtensionClassMethodArgumentMetadata return_value_metadata;
	uint32_t argument_count;
	GDExtensionPropertyInfo *arguments_info;
	GDExtensionClassMethodArgumentMetadata *arguments_metadata;
	uint32_t default_argument_count;
	GDExtensionVariantPtr *default_arguments;
} GDExtensionClassMethodInfo;

typedef void (*GDExtensionCallableCustomCall)(void *data, const GDExtensionConstVariantPtr *args, GDExtensionInt count, GDExtensionVariantPtr ret, GDExtensionCallError *error);
typedef void (*GDExtensionCallableCustomFree)(void *data);
typedef struct {
	void *callable_userdata;
	void *token;
	GDObjectInstanceID object_id;
	GDExtensionCallableCustomCall call_func;
	GDExtensionBool (*is_valid_func)(void *data);
	GDExtensionCallableCustomFree free_func;
	uint32_t (*hash_func)(void *data);
	GDExtensionBool (*equal_func)(void *a, void *b);
	GDExtensionBool (*less_than_func)(void *a, void *b);
	void (*to_string_func)(void *data, GDExtensionBool *valid, GDExtensionStringPtr out);
	GDExtensionInt (*get_argument_count_func)(void *data, GDExtensionBool *valid);
} GDExtensionCallableCustomInfo2;

typedef struct {
	GDExtensionInitializationLevel minimum_initialization_level;
	void *userdata;
	void (*initialize)(void *userdata, GDExtensionInitializationLevel level);
	void (*deinitialize)(void *userdata, GDExtensionInitializationLevel level);
} GDExtensionInitialization;

typedef void (*GDExtensionInterfaceFunctionPtr)();
typedef GDExtensionInterfaceFunctionPtr (*GDExtensionInterfaceGetProcAddress)(const char *name);

/* The engine's functions, by the name they are looked up with. */
#define FN(ret, name, ...) typedef ret (*GDExtensionInterface##name)(__VA_ARGS__);
FN(void *, MemAlloc2, size_t bytes, GDExtensionBool pad)
FN(void, CallableCustomCreate2, GDExtensionUninitializedTypePtr callable, GDExtensionCallableCustomInfo2 *info)
FN(void *, MemRealloc2, void *p, size_t bytes, GDExtensionBool pad)
FN(void, MemFree2, void *p, GDExtensionBool pad)
FN(void, PrintError, const char *what, const char *function, const char *file, int32_t line, GDExtensionBool editor)
FN(void, PrintErrorWithMessage, const char *what, const char *message, const char *function, const char *file, int32_t line, GDExtensionBool editor)
FN(void, PrintWarningWithMessage, const char *what, const char *message, const char *function, const char *file, int32_t line, GDExtensionBool editor)
FN(void, VariantNewCopy, GDExtensionUninitializedVariantPtr to, GDExtensionConstVariantPtr from)
FN(void, VariantNewNil, GDExtensionUninitializedVariantPtr to)
FN(void, VariantDestroy, GDExtensionVariantPtr v)
FN(GDExtensionVariantType, VariantGetType, GDExtensionConstVariantPtr v)
FN(GDExtensionBool, VariantCanConvertStrict, GDExtensionVariantType from, GDExtensionVariantType to)
FN(GDObjectInstanceID, VariantGetObjectInstanceId, GDExtensionConstVariantPtr v)
FN(GDExtensionVariantFromTypeConstructorFunc, GetVariantFromTypeConstructor, GDExtensionVariantType type)
FN(GDExtensionTypeFromVariantConstructorFunc, GetVariantToTypeConstructor, GDExtensionVariantType type)
FN(GDExtensionVariantGetInternalPtrFunc, GetVariantGetInternalPtrFunc, GDExtensionVariantType type)
FN(GDExtensionPtrOperatorEvaluator, VariantGetPtrOperatorEvaluator, GDExtensionVariantOperator op, GDExtensionVariantType left, GDExtensionVariantType right)
FN(GDExtensionPtrBuiltInMethod, VariantGetPtrBuiltinMethod, GDExtensionVariantType type, GDExtensionConstStringNamePtr method, GDExtensionInt hash)
FN(GDExtensionPtrConstructor, VariantGetPtrConstructor, GDExtensionVariantType type, int32_t which)
FN(GDExtensionPtrDestructor, VariantGetPtrDestructor, GDExtensionVariantType type)
FN(GDExtensionPtrUtilityFunction, VariantGetPtrUtilityFunction, GDExtensionConstStringNamePtr function, GDExtensionInt hash)
FN(GDExtensionInt, StringNewWithUtf8CharsAndLen2, GDExtensionUninitializedStringPtr to, const char *text, GDExtensionInt bytes)
FN(GDExtensionInt, StringToUtf8Chars, GDExtensionConstStringPtr s, char *text, GDExtensionInt max)
FN(void, StringNameNewWithUtf8CharsAndLen, GDExtensionUninitializedStringNamePtr to, const char *text, GDExtensionInt bytes)
#define PACKED_INDEX(T, name) \
	FN(T *, Packed##name##ArrayOperatorIndex, GDExtensionTypePtr array, GDExtensionInt i) \
	FN(const T *, Packed##name##ArrayOperatorIndexConst, GDExtensionConstTypePtr array, GDExtensionInt i)
PACKED_INDEX(uint8_t, Byte)
PACKED_INDEX(int32_t, Int32)
PACKED_INDEX(int64_t, Int64)
PACKED_INDEX(float, Float32)
PACKED_INDEX(double, Float64)
#undef PACKED_INDEX
#define PACKED_INDEX(name) \
	FN(GDExtensionTypePtr, Packed##name##ArrayOperatorIndex, GDExtensionTypePtr array, GDExtensionInt i) \
	FN(GDExtensionTypePtr, Packed##name##ArrayOperatorIndexConst, GDExtensionConstTypePtr array, GDExtensionInt i)
PACKED_INDEX(String)
PACKED_INDEX(Vector2)
PACKED_INDEX(Vector3)
PACKED_INDEX(Color)
PACKED_INDEX(Vector4)
#undef PACKED_INDEX
FN(GDExtensionVariantPtr, DictionaryOperatorIndex, GDExtensionTypePtr dictionary, GDExtensionConstVariantPtr key)
FN(void, ObjectMethodBindCall, GDExtensionMethodBindPtr method, GDExtensionObjectPtr object, const GDExtensionConstVariantPtr *args, GDExtensionInt count, GDExtensionUninitializedVariantPtr ret, GDExtensionCallError *error)
FN(void, ObjectMethodBindPtrcall, GDExtensionMethodBindPtr method, GDExtensionObjectPtr object, const GDExtensionConstTypePtr *args, GDExtensionTypePtr ret)
FN(void, ObjectDestroy, GDExtensionObjectPtr object)
FN(GDExtensionObjectPtr, GlobalGetSingleton, GDExtensionConstStringNamePtr name)
FN(void, ObjectSetInstance, GDExtensionObjectPtr object, GDExtensionConstStringNamePtr cls, GDExtensionClassInstancePtr instance)
FN(GDExtensionObjectPtr, ObjectGetInstanceFromId, GDObjectInstanceID id)
FN(GDObjectInstanceID, ObjectGetInstanceId, GDExtensionConstObjectPtr object)
FN(GDExtensionObjectPtr, RefGetObject, GDExtensionConstRefPtr ref)
FN(void, RefSetObject, GDExtensionRefPtr ref, GDExtensionObjectPtr object)
FN(GDExtensionObjectPtr, ClassdbConstructObject3, GDExtensionConstStringNamePtr cls)
FN(GDExtensionMethodBindPtr, ClassdbGetMethodBind, GDExtensionConstStringNamePtr cls, GDExtensionConstStringNamePtr method, GDExtensionInt hash)
FN(void, ClassdbRegisterExtensionClass6, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, GDExtensionConstStringNamePtr parent, const GDExtensionClassCreationInfo6 *info)
FN(void, ClassdbRegisterExtensionClassMethod, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, const GDExtensionClassMethodInfo *info)
FN(void, ClassdbRegisterExtensionClassIntegerConstant, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, GDExtensionConstStringNamePtr group, GDExtensionConstStringNamePtr name, GDExtensionInt value, GDExtensionBool bits)
FN(void, ClassdbRegisterExtensionClassProperty, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, const GDExtensionPropertyInfo *info, GDExtensionConstStringNamePtr setter, GDExtensionConstStringNamePtr getter)
FN(void, ClassdbRegisterExtensionClassPropertyGroup, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, GDExtensionConstStringPtr name, GDExtensionConstStringPtr prefix)
FN(void, ClassdbRegisterExtensionClassPropertySubgroup, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, GDExtensionConstStringPtr name, GDExtensionConstStringPtr prefix)
FN(void, ClassdbRegisterExtensionClassSignal, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls, GDExtensionConstStringNamePtr name, const GDExtensionPropertyInfo *args, GDExtensionInt count)
FN(void, ClassdbUnregisterExtensionClass, GDExtensionClassLibraryPtr library, GDExtensionConstStringNamePtr cls)
FN(void, EditorAddPlugin, GDExtensionConstStringNamePtr cls)
FN(void, EditorRemovePlugin, GDExtensionConstStringNamePtr cls)
#undef FN
#endif
