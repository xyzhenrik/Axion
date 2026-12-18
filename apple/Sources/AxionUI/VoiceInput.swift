import AVFoundation
import Foundation
import Observation
import Speech

// Voice search: the microphone button in the address field. `VoiceInputController` is the
// logic (permission, partial results into the field, stop on silence or a second tap, then
// submit); `SpeechRecognizing` hides the system's recogniser so tests can fake it, and
// `AppleSpeechRecognizer` is the real one (on-device recognition where the language supports
// it).

/// What the user decided about the microphone and speech recognition.
public enum VoicePermission: Equatable, Sendable {
    case granted
    case microphoneDenied
    case speechDenied
    /// Restricted by the system (screen time, a profile).
    case restricted
    /// No recogniser for this device or language.
    case unavailable
}

/// Why listening could not start or went wrong.
public enum VoiceFailure: Error, Equatable, Sendable {
    /// No recogniser or no audio input.
    case unavailable
    /// The recogniser stopped with an error (no speech heard, a lost network...).
    case recognition
}

/// What the recogniser reports while it listens.
public enum VoiceEvent: Equatable, Sendable {
    /// The words so far (the whole text again each time, not a delta).
    case partial(String)
    /// The recogniser is done; the text is final.
    case final(String)
    case failed(VoiceFailure)
}

/// The speech recogniser behind the microphone button.
@MainActor
public protocol SpeechRecognizing: AnyObject {
    /// Asks for the microphone and speech recognition (the system shows its prompts the first
    /// time).
    func requestPermission() async -> VoicePermission
    /// Starts listening; every event comes through `emit` on the main actor. Throws
    /// `VoiceFailure` when listening cannot start.
    func start(locale: Locale, emit: @escaping @MainActor @Sendable (VoiceEvent) -> Void) throws
    /// Stops listening and drops the session (no more events).
    func stop()
}

public enum VoiceState: Equatable, Sendable {
    case idle
    /// Waiting for the permission prompts.
    case requesting
    case listening
}

/// Something the user has to know: voice search cannot run.
public enum VoiceProblem: Equatable, Sendable {
    case microphoneDenied
    case speechDenied
    /// Restricted by the system, or no recogniser for the language.
    case unavailable
}

/// Tap, speak, partial results appear in the field, a pause or a second tap ends it, then the
/// text is submitted.
@MainActor
@Observable
public final class VoiceInputController {
    public private(set) var state = VoiceState.idle
    /// The words heard so far.
    public private(set) var transcript = ""
    /// Set when listening could not start (denied permission...); the view shows a message and
    /// clears it.
    public var problem: VoiceProblem?

    /// The language to recognise (the app's language).
    @ObservationIgnored public var locale: Locale
    /// Seconds of silence after words that end the search (`address.voice_silence_seconds`).
    @ObservationIgnored public var silence: TimeInterval
    /// Seconds to wait for the first words (`address.voice_start_timeout_seconds`).
    @ObservationIgnored public var startTimeout: TimeInterval
    /// The text so far, as it arrives (the field shows it).
    @ObservationIgnored public var onText: (String) -> Void = { _ in }
    /// The finished text (the search or address is submitted).
    @ObservationIgnored public var onSubmit: (String) -> Void = { _ in }

    @ObservationIgnored private let recognizer: any SpeechRecognizing
    @ObservationIgnored private var timer: Task<Void, Never>?
    /// Bumped when a session ends, so late events of an old one are ignored.
    @ObservationIgnored private var generation = 0

    public init(
        recognizer: any SpeechRecognizing, locale: Locale = .current, silence: TimeInterval = 1.5,
        startTimeout: TimeInterval = 6
    ) {
        self.recognizer = recognizer
        self.locale = locale
        self.silence = silence
        self.startTimeout = startTimeout
    }

    /// The microphone button: starts listening, or ends it and submits what was heard.
    public func toggle() {
        switch state {
        case .idle: begin()
        case .requesting: cancel()
        case .listening: finish()
        }
    }

    /// Stops without submitting (the field loses focus, the view goes away).
    public func cancel() {
        guard state != .idle else { return }
        end()
    }

    private func begin() {
        problem = nil
        transcript = ""
        state = .requesting
        generation += 1
        let session = generation
        Task { [weak self] in
            guard let self else { return }
            let permission = await recognizer.requestPermission()
            guard generation == session, state == .requesting else { return }
            switch permission {
            case .granted: startListening(session)
            case .microphoneDenied: stopWith(.microphoneDenied)
            case .speechDenied: stopWith(.speechDenied)
            case .restricted, .unavailable: stopWith(.unavailable)
            }
        }
    }

    private func startListening(_ session: Int) {
        do {
            try recognizer.start(locale: locale) { [weak self] event in
                self?.handle(event, session: session)
            }
            state = .listening
            arm(after: startTimeout)
        } catch {
            stopWith(.unavailable)
        }
    }

    private func stopWith(_ problem: VoiceProblem) {
        end()
        self.problem = problem
    }

    private func handle(_ event: VoiceEvent, session: Int) {
        guard session == generation, state == .listening else { return }
        switch event {
        case .partial(let text):
            transcript = text
            onText(text)
            arm(after: silence)
        case .final(let text):
            if !text.isEmpty {
                transcript = text
                onText(text)
            }
            finish()
        case .failed(let failure):
            if !transcript.isEmpty {
                finish()
            } else if failure == .unavailable {
                stopWith(.unavailable)
            } else {
                // Nothing was heard: quietly back to idle.
                end()
            }
        }
    }

    /// Ends listening; what was heard is submitted.
    private func finish() {
        let text = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
        end()
        if !text.isEmpty { onSubmit(text) }
    }

    private func end() {
        timer?.cancel()
        timer = nil
        generation += 1
        recognizer.stop()
        state = .idle
    }

    private func arm(after seconds: TimeInterval) {
        timer?.cancel()
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            self?.silenceElapsed()
        }
    }

    /// The pause (or the wait for a first word) ran out: with words heard the search is
    /// submitted, without them listening just ends.
    public func silenceElapsed() {
        guard state == .listening else { return }
        if transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { end() } else { finish() }
    }
}

/// Picks the recognition language: the app's language (`de`, `pt-BR`) among the languages the
/// recogniser supports, preferring the system's region.
public enum SpeechLocale {
    public static func best(for language: String, supported: [Locale], current: Locale = .current) -> Locale {
        let wanted = language.replacingOccurrences(of: "_", with: "-")
        if let exact = supported.first(where: {
            $0.identifier(.bcp47).caseInsensitiveCompare(wanted) == .orderedSame
        }) {
            return exact
        }
        let base = wanted.split(separator: "-").first.map(String.init)?.lowercased() ?? wanted.lowercased()
        let sameLanguage = supported.filter { $0.language.languageCode?.identifier.lowercased() == base }
        if let region = current.region,
            let match = sameLanguage.first(where: { $0.region == region })
        {
            return match
        }
        return sameLanguage.first ?? current
    }
}

// MARK: The system's recogniser

/// `SFSpeechRecognizer` fed by `AVAudioEngine`. Recognition is on-device when the language
/// supports it, so nothing is sent to Apple then.
@MainActor
public final class AppleSpeechRecognizer: SpeechRecognizing {
    private var engine: AVAudioEngine?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var session = 0

    public init() {}

    public func requestPermission() async -> VoicePermission {
        switch await Self.speechAuthorization() {
        case .authorized: break
        case .denied, .notDetermined: return .speechDenied
        case .restricted: return .restricted
        @unknown default: return .unavailable
        }
        return await AVAudioApplication.requestRecordPermission() ? .granted : .microphoneDenied
    }

    /// Not main-actor isolated: the system calls the handler on a background queue.
    nonisolated private static func speechAuthorization() async -> SFSpeechRecognizerAuthorizationStatus {
        await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { status in
                continuation.resume(returning: status)
            }
        }
    }

    public func start(locale: Locale, emit: @escaping @MainActor @Sendable (VoiceEvent) -> Void) throws {
        stop()
        let language = SpeechLocale.best(
            for: locale.identifier(.bcp47), supported: Array(SFSpeechRecognizer.supportedLocales()))
        guard let recognizer = SFSpeechRecognizer(locale: language) ?? SFSpeechRecognizer(),
            recognizer.isAvailable
        else { throw VoiceFailure.unavailable }

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        request.taskHint = .search
        if recognizer.supportsOnDeviceRecognition { request.requiresOnDeviceRecognition = true }

        #if os(iOS)
            let audio = AVAudioSession.sharedInstance()
            do {
                try audio.setCategory(.record, mode: .measurement, options: .duckOthers)
                try audio.setActive(true, options: .notifyOthersOnDeactivation)
            } catch {
                throw VoiceFailure.unavailable
            }
        #endif

        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            deactivateAudioSession()
            throw VoiceFailure.unavailable
        }
        Self.installTap(on: input, format: format, request: request)
        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: 0)
            deactivateAudioSession()
            throw VoiceFailure.unavailable
        }

        session += 1
        let mine = session
        task = recognizer.recognitionTask(with: request, resultHandler: Self.resultHandler { [weak self] event in
            // Events of a stopped session are dropped.
            guard let self, self.session == mine else { return }
            emit(event)
        })
        self.engine = engine
        self.request = request
    }

    public func stop() {
        session += 1
        if let engine {
            engine.stop()
            engine.inputNode.removeTap(onBus: 0)
        }
        request?.endAudio()
        task?.cancel()
        engine = nil
        request = nil
        task = nil
        deactivateAudioSession()
    }

    private func deactivateAudioSession() {
        #if os(iOS)
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    /// Not main-actor isolated: the audio thread calls the tap.
    nonisolated private static func installTap(
        on input: AVAudioInputNode, format: AVAudioFormat, request: SFSpeechAudioBufferRecognitionRequest
    ) {
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
            request.append(buffer)
        }
    }

    /// Turns the recogniser's callback (on a background queue) into main-actor events.
    nonisolated private static func resultHandler(
        _ deliver: @escaping @MainActor @Sendable (VoiceEvent) -> Void
    ) -> @Sendable (SFSpeechRecognitionResult?, Error?) -> Void {
        { result, error in
            let text = result?.bestTranscription.formattedString
            let isFinal = result?.isFinal ?? false
            let failed = error != nil
            Task { @MainActor in
                if let text, !failed {
                    deliver(isFinal ? .final(text) : .partial(text))
                } else if failed {
                    deliver(.failed(.recognition))
                }
            }
        }
    }
}
