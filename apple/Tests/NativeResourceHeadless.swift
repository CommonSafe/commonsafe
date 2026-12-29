// Compiled only by the local native headless regression harness.
extension SyntheticSyncHeadless {
    static func checkNativeResourceLifetime() {
        var released: [Int] = []
        var first: NativeResource<Int>? = NativeResource(1) { released.append($0) }
        precondition(first?.value == 1)
        first?.close()
        first?.close()
        precondition(first?.value == nil && released == [1])
        first = nil
        precondition(released == [1])

        var second: NativeResource<Int>? = NativeResource(2) { released.append($0) }
        precondition(second?.value == 2)
        second = nil
        precondition(released == [1, 2])
        print("PASS native resource release exactly once on explicit close and ARC")
        checkNativeUTF8Boundary()
    }

    static func checkNativeUTF8Boundary() {
        precondition(decodeUTF8(nil, 0) == "")
        precondition(decodeUTF8(nil, 1) == nil)
        precondition(decodeUTF8(nil, -1) == nil)
        let valid = Array("Fictional é🙂".utf8)
        precondition(valid.withUnsafeBufferPointer {
            decodeUTF8($0.baseAddress, $0.count).map { Array($0.utf8) } == valid
        })
        for malformed: [UInt8] in [[0xC3, 0x28], [0xED, 0xA0, 0x80], [0xC0, 0xAF]] {
            precondition(malformed.withUnsafeBufferPointer { decodeUTF8($0.baseAddress, $0.count) == nil })
        }
        var output = ValidatedOutput(["first"])
        precondition(output.result == ["first"])
        output.reject()
        output.value.append("later")
        precondition(output.result == nil)
        print("PASS exact UTF-8, valid empty, malformed/null refusal and whole-result invalidation")
        checkExactNameBoundary()
    }

    static func checkExactNameBoundary() {
        let malformed = Data([0xC3, 0x28])
        precondition(CreatedCustomField(id: malformed, protected: true) == nil)
        precondition(CreatedAttachment(id: malformed, size: 1, protected: true) == nil)
        precondition(ImportSheetName(id: 0, exact: malformed) == nil)
        precondition(MergeRowKey(kind: 0, name: malformed) == nil)

        let decomposed = Data("e\u{301}".utf8)
        let composed = Data("é".utf8)
        precondition(CreatedCustomField(id: decomposed, protected: true)?.id == decomposed)
        precondition(CreatedAttachment(id: composed, size: 1, protected: true)?.id == composed)
        precondition(ImportSheetName(id: 1, exact: decomposed)?.exact == decomposed)
        let first = MergeRowKey(kind: 0, name: decomposed)
        let second = MergeRowKey(kind: 0, name: composed)
        precondition(first?.name == decomposed && second?.name == composed && first != second)
        precondition(first?.label == second?.label)
        print("PASS invalid exact names rejected, canonical lookalikes retain distinct byte identity")
    }
}
